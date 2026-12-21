//! C-ABI round-trip, null-pointer safety, memory-free, and header-sync tests for `quotabar-ffi`.

#![allow(
    unsafe_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::too_many_lines,
    clippy::multiple_unsafe_ops_per_block,
    clippy::undocumented_unsafe_blocks
)]

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::PathBuf;
use std::ptr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use quotabar_ffi::abi;
use serde_json::{Value, json};

fn take_c_json(ptr: *mut c_char) -> Value {
    assert!(!ptr.is_null(), "FFI returned null JSON pointer");
    let text = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap().to_owned();
    unsafe { abi::quotabar_ffi_string_free(ptr) };
    serde_json::from_str(&text).unwrap()
}

fn invoke_json(op: &str, req: &Value) -> Value {
    let c_op = CString::new(op).unwrap();
    let c_req = CString::new(req.to_string()).unwrap();
    take_c_json(unsafe { abi::quotabar_ffi_invoke(c_op.as_ptr(), c_req.as_ptr()) })
}

fn temp_dir(label: &str) -> PathBuf {
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "quotabar-ffi-{label}-{}-{stamp}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn header_contains_all_exported_c_abi_symbols() {
    let header = include_str!("../include/quotabar_ffi.h");
    let modulemap = include_str!("../include/module.modulemap");
    assert!(modulemap.contains("module CQuotaBarFFI"));
    assert!(modulemap.contains("header \"quotabar_ffi.h\""));
    for symbol in [
        "quotabar_ffi_abi_version",
        "quotabar_ffi_string_free",
        "quotabar_ffi_invoke",
        "quotabar_ffi_instance_lock_acquire",
        "quotabar_ffi_instance_lock_free",
        "quotabar_ffi_download_asset",
        "quotabar_ffi_download_cancel_new",
        "quotabar_ffi_download_cancel_trigger",
        "quotabar_ffi_download_cancel_free",
        "quotabar_ffi_download_cache_open",
        "quotabar_ffi_download_cache_free",
        "quotabar_ffi_protocol_new",
        "quotabar_ffi_protocol_step",
        "quotabar_ffi_protocol_free",
        "quotabar_ffi_runtime_new",
        "quotabar_ffi_runtime_command",
        "quotabar_ffi_runtime_free",
        "quotabar_ffi_warning_new",
        "quotabar_ffi_warning_step",
        "quotabar_ffi_warning_free",
        "quotabar_ffi_experience_new",
        "quotabar_ffi_experience_step",
        "quotabar_ffi_experience_free",
        "quotabar_ffi_presentation_new",
        "quotabar_ffi_presentation_step",
        "quotabar_ffi_presentation_free",
        "quotabar_ffi_message_center_open",
        "quotabar_ffi_message_center_step",
        "quotabar_ffi_message_center_free",
        "quotabar_ffi_bark_delivery_open",
        "quotabar_ffi_bark_delivery_step",
        "quotabar_ffi_bark_delivery_free",
    ] {
        assert!(header.contains(symbol), "Header missing symbol {symbol}");
    }
}

#[test]
fn null_pointers_and_unknown_ops_are_defended_safely() {
    unsafe {
        abi::quotabar_ffi_string_free(ptr::null_mut());
        abi::quotabar_ffi_instance_lock_free(ptr::null_mut());
        abi::quotabar_ffi_download_cache_free(ptr::null_mut());
        abi::quotabar_ffi_protocol_free(ptr::null_mut());
        abi::quotabar_ffi_runtime_free(ptr::null_mut());
        abi::quotabar_ffi_warning_free(ptr::null_mut());
        abi::quotabar_ffi_experience_free(ptr::null_mut());
        abi::quotabar_ffi_presentation_free(ptr::null_mut());
        abi::quotabar_ffi_message_center_free(ptr::null_mut());
        abi::quotabar_ffi_bark_delivery_free(ptr::null_mut());
    }

    let null_op = take_c_json(unsafe { abi::quotabar_ffi_invoke(ptr::null(), ptr::null()) });
    assert_eq!(null_op["error"]["code"], "null_or_invalid_op");

    let unknown = invoke_json("does.not.exist", &json!({}));
    assert_eq!(unknown["error"]["code"], "unknown_op");

    let mut err_ptr: *mut c_char = ptr::null_mut();
    assert!(
        unsafe { abi::quotabar_ffi_instance_lock_acquire(ptr::null(), &raw mut err_ptr) }.is_null()
    );
    assert!(!err_ptr.is_null());
    unsafe { abi::quotabar_ffi_string_free(err_ptr) };

    let mut err_ptr2: *mut c_char = ptr::null_mut();
    assert!(
        unsafe { abi::quotabar_ffi_download_cache_open(ptr::null(), &raw mut err_ptr2) }.is_null()
    );
    assert!(!err_ptr2.is_null());
    unsafe { abi::quotabar_ffi_string_free(err_ptr2) };

    assert!(unsafe { abi::quotabar_ffi_message_center_open(ptr::null()) }.is_null());
    assert!(unsafe { abi::quotabar_ffi_bark_delivery_open(ptr::null()) }.is_null());

    let null_proto =
        take_c_json(unsafe { abi::quotabar_ffi_protocol_step(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_proto["error"]["code"], "null_handle");

    let null_rt =
        take_c_json(unsafe { abi::quotabar_ffi_runtime_command(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_rt["error"]["code"], "null_handle");

    let null_warn =
        take_c_json(unsafe { abi::quotabar_ffi_warning_step(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_warn["error"]["code"], "null_handle");

    let null_exp =
        take_c_json(unsafe { abi::quotabar_ffi_experience_step(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_exp["error"]["code"], "null_handle");

    let null_pres =
        take_c_json(unsafe { abi::quotabar_ffi_presentation_step(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_pres["error"]["code"], "null_handle");

    let null_mc =
        take_c_json(unsafe { abi::quotabar_ffi_message_center_step(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_mc["error"]["code"], "null_handle");

    let null_bark =
        take_c_json(unsafe { abi::quotabar_ffi_bark_delivery_step(ptr::null_mut(), ptr::null()) });
    assert_eq!(null_bark["error"]["code"], "null_handle");
}

#[test]
fn stateless_model_policy_and_store_round_trips_succeed() {
    let compat = invoke_json("compat.constants", &json!({}));
    assert_eq!(compat["ok"]["macosBundleId"], "com.jace.codex-quota");
    assert_eq!(compat["ok"]["dataDirName"], "CodexUsageSidebar");

    let ver = invoke_json("product.version.parse", &json!({ "raw": "1.7.1-beta.2" }));
    assert_eq!(ver["ok"]["isBeta"], true);
    assert_eq!(ver["ok"]["numericVersion"], "1.7.1");

    let lang = invoke_json("language.resolve", &json!({ "locale": "zh-Hant-TW" }));
    assert_eq!(lang["ok"], "zh-TW");

    let color = invoke_json("color.resolve", &json!({ "remainingPercent": 76 }));
    assert!(color["ok"]["hue"].as_f64().unwrap() > 0.1);

    let decoded = invoke_json(
        "decode.rate_limit_response",
        &json!({
            "rawJson": r#"{"result":{"rateLimits":{"limitId":"codex","primary":{"usedPercent":24,"resetsAt":1785628824}}}}"#,
            "receivedAt": "2026-08-01T00:00:00Z"
        }),
    );
    assert_eq!(decoded["ok"]["primary"]["remainingPercent"], 76);

    let bark = invoke_json(
        "policy.bark_encode",
        &json!({ "deviceKey": "validKey123", "title": "QuotaBar", "body": "Ready" }),
    );
    assert!(bark["ok"].as_str().unwrap().contains("validKey123"));

    let dir = temp_dir("stores");
    let ch_path = dir.join("update-channel.json");
    let save_ch = invoke_json(
        "store.update_channel.save",
        &json!({ "path": ch_path.to_string_lossy(), "enabled": true }),
    );
    assert_eq!(save_ch["ok"], true);
    let load_ch = invoke_json(
        "store.update_channel.load",
        &json!({ "path": ch_path.to_string_lossy() }),
    );
    assert_eq!(load_ch["ok"], true);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opaque_handles_round_trip_and_free_cleanly() {
    let dir = temp_dir("handles");

    // 1. InstanceLock exclusive conflict and release
    let lock_path = CString::new(dir.join("standalone.lock").to_string_lossy().as_ref()).unwrap();
    let mut err: *mut c_char = ptr::null_mut();
    let first =
        unsafe { abi::quotabar_ffi_instance_lock_acquire(lock_path.as_ptr(), &raw mut err) };
    assert!(!first.is_null());
    assert!(err.is_null());

    let second =
        unsafe { abi::quotabar_ffi_instance_lock_acquire(lock_path.as_ptr(), &raw mut err) };
    assert!(second.is_null());
    assert!(!err.is_null());
    unsafe { abi::quotabar_ffi_string_free(err) };

    unsafe { abi::quotabar_ffi_instance_lock_free(first) };
    let third =
        unsafe { abi::quotabar_ffi_instance_lock_acquire(lock_path.as_ptr(), ptr::null_mut()) };
    assert!(!third.is_null());
    unsafe { abi::quotabar_ffi_instance_lock_free(third) };

    // 2. Protocol handle handshake round-trip
    let proto = abi::quotabar_ffi_protocol_new(0);
    assert!(!proto.is_null());
    let begin_cmd = CString::new(r#"{"cmd":"beginSession","nowMs":1785628000000}"#).unwrap();
    let begin_res =
        take_c_json(unsafe { abi::quotabar_ffi_protocol_step(proto, begin_cmd.as_ptr()) });
    assert_eq!(
        begin_res["ok"]["outgoingLines"].as_array().unwrap().len(),
        1
    );
    unsafe { abi::quotabar_ffi_protocol_free(proto) };

    // 3. Warning + Experience + Presentation handles
    let warn = unsafe { abi::quotabar_ffi_warning_new(ptr::null()) };
    let warn_cmd = CString::new(r#"{"cmd":"state"}"#).unwrap();
    let warn_res = take_c_json(unsafe { abi::quotabar_ffi_warning_step(warn, warn_cmd.as_ptr()) });
    assert!(warn_res["ok"].is_object());
    unsafe { abi::quotabar_ffi_warning_free(warn) };

    let exp = unsafe { abi::quotabar_ffi_experience_new(ptr::null()) };
    let exp_cmd = CString::new(r#"{"cmd":"preferences"}"#).unwrap();
    let exp_res = take_c_json(unsafe { abi::quotabar_ffi_experience_step(exp, exp_cmd.as_ptr()) });
    assert_eq!(exp_res["ok"]["moods"], true);
    unsafe { abi::quotabar_ffi_experience_free(exp) };

    let pres = abi::quotabar_ffi_presentation_new();
    let pres_cmd = CString::new(r#"{"cmd":"activeId"}"#).unwrap();
    let pres_res =
        take_c_json(unsafe { abi::quotabar_ffi_presentation_step(pres, pres_cmd.as_ptr()) });
    assert!(pres_res["ok"].is_null());
    unsafe { abi::quotabar_ffi_presentation_free(pres) };

    // 4. MessageCenterStore + BarkDeliveryStore handles
    let mc_path = CString::new(dir.join("message-center.json").to_string_lossy().as_ref()).unwrap();
    let mc = unsafe { abi::quotabar_ffi_message_center_open(mc_path.as_ptr()) };
    assert!(!mc.is_null());
    let mc_snap = CString::new(r#"{"cmd":"snapshot"}"#).unwrap();
    let mc_res =
        take_c_json(unsafe { abi::quotabar_ffi_message_center_step(mc, mc_snap.as_ptr()) });
    assert_eq!(mc_res["ok"]["unreadCount"], 0);
    unsafe { abi::quotabar_ffi_message_center_free(mc) };

    let bark_path =
        CString::new(dir.join("bark-deliveries.json").to_string_lossy().as_ref()).unwrap();
    let bark = unsafe { abi::quotabar_ffi_bark_delivery_open(bark_path.as_ptr()) };
    assert!(!bark.is_null());
    unsafe { abi::quotabar_ffi_bark_delivery_free(bark) };

    let _ = std::fs::remove_dir_all(&dir);
}

unsafe extern "C" fn on_runtime_test_event(event_json: *const c_char, user_data: *mut c_void) {
    if event_json.is_null() || user_data.is_null() {
        return;
    }
    let text = unsafe { CStr::from_ptr(event_json) }.to_string_lossy();
    if let Ok(val) = serde_json::from_str::<Value>(&text) {
        let ptr = user_data.cast::<Mutex<Vec<Value>>>();
        let mutex = unsafe { &*ptr };
        if let Ok(mut list) = mutex.lock() {
            list.push(val);
        }
    }
}

#[test]
fn runtime_handle_delivers_events_via_c_callback() {
    let python = ["python3", "python"].into_iter().find(|cmd| {
        std::process::Command::new(cmd)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    let Some(python) = python else {
        return;
    };

    let dir = temp_dir("runtime-cb");
    let script = dir.join("fake.py");
    std::fs::write(
        &script,
        r#"
import json, sys
for line in sys.stdin:
    msg = json.loads(line)
    if msg.get("method") == "initialize":
        print(json.dumps({"id": msg["id"], "result": {}}), flush=True)
    elif msg.get("method") == "account/rateLimits/read":
        print(json.dumps({"id": msg["id"], "result": {"rateLimits": {"limitId": "codex", "primary": {"usedPercent": 15, "resetsAt": 1785628824}}}}), flush=True)
"#,
    )
    .unwrap();

    let events: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
    let user_data = Arc::into_raw(Arc::clone(&events)) as *mut c_void;

    let cfg = json!({
        "executable": python,
        "arguments": ["-u", script.to_string_lossy()],
        "restartDelaysMs": [],
        "shutdownGraceMs": 200
    });
    let c_cfg = CString::new(cfg.to_string()).unwrap();
    let rt = unsafe {
        abi::quotabar_ffi_runtime_new(
            c_cfg.as_ptr(),
            Some(on_runtime_test_event),
            user_data,
            ptr::null_mut(),
        )
    };
    assert!(!rt.is_null());

    let start_cmd = CString::new(r#"{"cmd":"start"}"#).unwrap();
    let start_res =
        take_c_json(unsafe { abi::quotabar_ffi_runtime_command(rt, start_cmd.as_ptr()) });
    assert_eq!(start_res["ok"], true);

    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if events
            .lock()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "quota" && v["snapshot"]["primary"]["remainingPercent"] == 85)
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }

    unsafe { abi::quotabar_ffi_runtime_free(rt) };
    let _reclaimed = unsafe { Arc::from_raw(user_data.cast::<Mutex<Vec<Value>>>()) };

    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|v| v["kind"] == "quota" && v["snapshot"]["primary"]["remainingPercent"] == 85),
        "expected quota event via C callback"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
