//! Import ABI and canonical theme wire-format golden.
#![cfg(feature = "script")]

use std::ffi::CStr;
use std::ptr;

use meowpuut_ffi::script::{mpl_free_json, mpl_import_theme};
use serde_json::Value;

const SOURCE: &[u8] = include_bytes!("../../../Tests/import_corpus/golden.meow");
const PARAMS: &[u8] = include_bytes!("../../../Tests/import_corpus/golden-params.json");
const GOLDEN: &str = include_str!("../../../Tests/import_corpus/golden-theme.json");

#[allow(unsafe_code)]
fn run(source: &[u8], params: &[u8]) -> Value {
    // SAFETY: source and params supply their own readable lengths.
    let out = unsafe { mpl_import_theme(source.as_ptr(), source.len(), params.as_ptr(), params.len()) };
    assert!(!out.is_null());
    // SAFETY: the successful ABI call returns an owned C string.
    let json = unsafe { CStr::from_ptr(out) }.to_bytes().to_vec();
    // SAFETY: the owned allocation is freed once, after copying.
    unsafe { mpl_free_json(out) };
    serde_json::from_slice(&json).unwrap()
}

#[test]
#[allow(unsafe_code)]
fn import_abi_bakes_the_golden_and_returns_repeatable_diagnostics() {
    let result = run(SOURCE, PARAMS);
    assert_eq!(result["ok"], true, "{result}");
    assert_eq!(result["version"], "8.0");
    assert_eq!(result["theme_json"].as_str(), Some(GOLDEN.trim_end()));
    assert_eq!(result["params_schema"][1]["range"], serde_json::json!([4.0, 14.0]));
    assert_eq!(result["params_schema"][1]["step"], 2.0);
    assert_eq!(result["params_schema"][1]["default"], 8.0);
    assert_eq!(result["params_schema"][3]["members"], serde_json::json!(["cool", "warm"]));
    assert_eq!(run(SOURCE, PARAMS), result);

    for params in [b"{".as_slice(), br#"{"radius":true}"#, br#"{"unused":8}"#] {
        let error = run(SOURCE, params);
        assert_eq!(error["ok"], false);
        assert_eq!(error["version"], "8.0");
        assert!(error["theme_json"].is_null());
        assert!(error["diagnostics"].as_array().unwrap().iter().any(|d| d["code"] == "E-IMP-001"));
    }

    // SAFETY: NULL is allowed for free, and an invalid source pair is
    // explicitly rejected by the ABI before dereferencing it.
    let bad = unsafe { mpl_import_theme(ptr::null(), 1, ptr::null(), 0) };
    assert!(bad.is_null());
    // SAFETY: free(NULL) is part of the ABI contract.
    unsafe { mpl_free_json(bad) };
}
