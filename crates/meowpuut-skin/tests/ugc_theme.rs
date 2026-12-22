//! End-to-end tests for Open UGC Theme Schema v2 (`ugc_schema` + `ugc_package`).

use std::fs;
use std::path::PathBuf;

use meowpuut_flags::contains_flag;
use meowpuut_skin::codec::{hex_encode, sha256};
use meowpuut_skin::image::{encode as encode_png, Rgba};
use meowpuut_skin::sound;
use meowpuut_skin::ugc_package::{
    decode_share_code, encode_share_code, export_installed, install_code, install_dir,
    install_package, list_installed_json, pack_theme, remove_installed, unpack_theme,
    verify_installed, verify_installed_json, MAX_UGC_INSTALLED, THEME_MAGIC,
};
use meowpuut_skin::ugc_normalize::normalize_lenient_theme;
use meowpuut_skin::ugc_schema::{default_theme_json, validate_and_rewrite};
use meowpuut_skin::Code;
use serde_json::{json, Value};

fn temp_dir(tag: &str) -> PathBuf {
    let mut dir = std::env::temp_dir();
    let mut rnd = [0u8; 8];
    getrandom::fill(&mut rnd).unwrap();
    let suffix: String = rnd.iter().map(|b| format!("{b:02x}")).collect();
    dir.push(format!("meowpuut-ugc-{tag}-{suffix}"));
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn solid_png(width: u32, height: u32, rgba: [u8; 4]) -> Vec<u8> {
    let mut pixels = Vec::with_capacity((width * height * 4) as usize);
    for _ in 0..(width * height) {
        pixels.extend_from_slice(&rgba);
    }
    encode_png(&Rgba { width, height, pixels }).unwrap()
}

fn short_wav() -> Vec<u8> {
    // 100 ms of gentle 440 Hz tone at 44100 Hz.
    let samples: Vec<i16> = (0..4410)
        .map(|i| {
            let env = 1.0 - (i as f64 / 4410.0);
            ((i as f64 * 440.0 * std::f64::consts::TAU / 44100.0).sin() * 8000.0 * env) as i16
        })
        .collect();
    sound::encode(&samples)
}

#[test]
fn default_theme_is_valid_and_idempotent() {
    let json = default_theme_json("sakura_milk", "櫻花奶茶").unwrap();
    let r1 = validate_and_rewrite(json.as_bytes(), &[]).unwrap();
    assert_eq!(r1.id, "sakura_milk");
    assert_eq!(r1.name, "櫻花奶茶");
    assert!(!r1.has_binary_assets);
    assert!(r1.warnings.is_empty(), "unexpected warnings: {:?}", r1.warnings);
    assert_eq!(r1.files.len(), 1);
    assert_eq!(r1.files[0].0, "theme.json");
    // Canonical bytes must be identical on re-validation.
    let r2 = validate_and_rewrite(&r1.files[0].1, &[]).unwrap();
    assert_eq!(r1.files[0].1, r2.files[0].1);
}

#[test]
fn share_code_roundtrip_anonymizes_text_whitespace_and_checksum_rejection() {
    let json = default_theme_json("matcha_glass", "抹茶琉璃").unwrap();
    let code = encode_share_code(json.as_bytes()).unwrap();
    assert!(code.starts_with("MPT2-"));

    // Chat wrapper with anti-scalping notice + line breaks must decode cleanly, with neutral placeholder metadata.
    let wrapped = format!(
        "【喵撲輸入法免費自訂主題｜嚴禁商業售賣，切勿付費購買】\n  {}\n  {}  （免費分享）",
        &code[..24],
        &code[24..]
    );
    let decoded = decode_share_code(&wrapped).unwrap();
    assert!(decoded.id.starts_with("shared_"));
    assert!(decoded.name.starts_with("自訂主題 #"));
    assert!(decoded.author.is_none());

    // Flipping one character in payload must fail checksum.
    let mut tampered = code.clone().into_bytes();
    let idx = tampered.len() - 4;
    tampered[idx] = if tampered[idx] == b'A' { b'B' } else { b'A' };
    let err = decode_share_code(std::str::from_utf8(&tampered).unwrap()).unwrap_err();
    assert_eq!(err.code, Code::Payload);

    // Wrong prefix rejected as Malformed.
    assert_eq!(decode_share_code("MPR2-AAAA").unwrap_err().code, Code::Malformed);
}

#[test]
fn package_roundtrip_with_background_spacemark_and_sound() {
    let mut val: Value = serde_json::from_str(&default_theme_json("night_cafe", "深夜咖啡館").unwrap()).unwrap();
    val["meta"]["author"] = json!("Momo");
    val["surface"]["material"] = json!("frosted");
    val["surface"]["background"] = json!({
        "image": "bg_cafe",
        "fit": "cover",
        "blur": 8.0,
        "scrimColor": "#1A1412",
        "scrimOpacity": 0.45
    });
    val["assets"] = json!({
        "spaceMark": {"image": "space_paw", "size": [16, 16]},
        "sounds": {
            "gainDb": -2.0,
            "files": {"key": ["key-tap"]}
        }
    });
    let theme_bytes = serde_json::to_vec(&val).unwrap();
    let bg_png = solid_png(320, 200, [40, 30, 28, 255]);
    // spaceMark size [16, 16] at SCALE=3 -> 48x48 pixels.
    let mark_png = solid_png(48, 48, [255, 220, 230, 255]);
    let tap_wav = short_wav();

    // Share code automatically strips local binary assets & text into pure-code placeholder.
    let stripped_code = encode_share_code(&theme_bytes).unwrap();
    let stripped_decoded = decode_share_code(&stripped_code).unwrap();
    assert!(!stripped_decoded.has_binary_assets);
    assert!(stripped_decoded.id.starts_with("shared_"));
    assert!(stripped_decoded.name.starts_with("自訂主題 #"));
    assert!(stripped_decoded.author.is_none());

    let (pkg, rewritten) = pack_theme(
        &theme_bytes,
        &[("bg_cafe.png", &bg_png), ("space_paw.png", &mark_png), ("key-tap.wav", &tap_wav)],
    )
    .unwrap();
    assert!(pkg.starts_with(THEME_MAGIC));
    assert!(rewritten.has_binary_assets);
    assert_eq!(rewritten.files.len(), 4);

    // Unpack + re-validate must succeed (including canonical "pixels": [320, 200]).
    let unpacked = unpack_theme(&pkg).unwrap();
    assert_eq!(unpacked.id, "night_cafe");
    assert_eq!(unpacked.author.as_deref(), Some("Momo"));
    let parsed_theme: Value = serde_json::from_slice(
        &unpacked.files.iter().find(|(n, _)| n == "theme.json").unwrap().1,
    )
    .unwrap();
    assert_eq!(parsed_theme["surface"]["background"]["pixels"], json!([320, 200]));

    // Corrupting a payload byte must fail payload SHA-256 check.
    let mut bad_pkg = pkg.clone();
    let last = bad_pkg.len() - 1;
    bad_pkg[last] ^= 0xFF;
    assert_eq!(unpack_theme(&bad_pkg).unwrap_err().code, Code::Payload);
}

#[test]
fn layout_safety_and_asset_hygiene_invariants() {
    let base: Value = serde_json::from_str(&default_theme_json("inv_test", "邊界測試").unwrap()).unwrap();

    // Missing mandatory bottomRow slot ("return").
    let mut missing_return = base.clone();
    missing_return["layout"]["bottomRow"] = json!(["symbols", "toggleLang", "emoji", "space"]);
    assert_eq!(
        validate_and_rewrite(&serde_json::to_vec(&missing_return).unwrap(), &[]).unwrap_err().code,
        Code::Manifest
    );

    // Duplicate bottomRow slot.
    let mut dup_slot = base.clone();
    dup_slot["layout"]["bottomRow"] = json!(["symbols", "toggleLang", "space", "space", "return"]);
    assert_eq!(
        validate_and_rewrite(&serde_json::to_vec(&dup_slot).unwrap(), &[]).unwrap_err().code,
        Code::Manifest
    );

    // Unreadable contrast (< 2.2) without custom background must be rejected.
    let mut low_contrast = base.clone();
    low_contrast["palette"]["light"]["keyChar"] = json!("#FFFFFF");
    low_contrast["palette"]["light"]["keyText"] = json!("#F5F5F5");
    assert_eq!(
        validate_and_rewrite(&serde_json::to_vec(&low_contrast).unwrap(), &[]).unwrap_err().code,
        Code::Manifest
    );

    // The return key's legend is pillText on the accent: an unreadable pair there is refused too.
    let mut faint_return = base.clone();
    faint_return["palette"]["light"]["accent"] = json!("#777777");
    faint_return["palette"]["light"]["pillText"] = json!("#787878");
    faint_return["palette"]["light"]["pill"] = json!(["#FFFFFF", "#F0F0F0"]);
    let error = validate_and_rewrite(&serde_json::to_vec(&faint_return).unwrap(), &[]).unwrap_err();
    assert!(error.detail.contains("pillText/accent contrast"), "{}", error.detail);
    // Lenient import repairs the same pair instead of refusing it.
    normalize_lenient_theme(&mut faint_return);
    assert!(validate_and_rewrite(&serde_json::to_vec(&faint_return).unwrap(), &[]).is_ok());

    // Unused extra file in archive must be rejected.
    let extra_png = solid_png(24, 24, [1, 2, 3, 255]);
    assert_eq!(
        validate_and_rewrite(&serde_json::to_vec(&base).unwrap(), &[("extra.png", &extra_png)])
            .unwrap_err()
            .code,
        Code::Manifest
    );

    // Oversized background PNG (> 1200px wide) rejected.
    let mut big_bg = base.clone();
    big_bg["surface"]["background"] = json!({
        "image": "huge_bg", "fit": "cover", "blur": 0.0, "scrimColor": "#000000", "scrimOpacity": 0.0
    });
    let huge_png = solid_png(1201, 10, [10, 20, 30, 255]);
    assert_eq!(
        validate_and_rewrite(&serde_json::to_vec(&big_bg).unwrap(), &[("huge_bg.png", &huge_png)])
            .unwrap_err()
            .code,
        Code::Image
    );
}

#[test]
fn flags_are_refused_in_quick_marks_names_and_key_labels() {
    // Escaped on purpose: two regional indicators that name no country.
    const FLAG: &str = "\u{1F1E6}\u{1F1E6}";
    let base: Value = serde_json::from_str(&default_theme_json("flag_test", "旗幟測試").unwrap()).unwrap();
    let mut label_ok = base.clone();
    label_ok["keycap"]["overrides"] = json!({"space": {"label": "喵"}});
    assert!(validate_and_rewrite(&serde_json::to_vec(&label_ok).unwrap(), &[]).is_ok());

    for (field, path, value) in [
        ("layout.quickMarks[1]", ["layout", "quickMarks"], json!(["，", FLAG, "。"])),
        ("meta.name", ["meta", "name"], json!(format!("{FLAG}主題"))),
        ("meta.author", ["meta", "author"], json!(format!("喵{FLAG}"))),
        ("keycap.overrides.space.label", ["keycap", "overrides"], json!({"space": {"label": FLAG}})),
    ] {
        let mut theme = label_ok.clone();
        theme[path[0]][path[1]] = value;
        let error = validate_and_rewrite(&serde_json::to_vec(&theme).unwrap(), &[]).unwrap_err();
        assert_eq!(error.code, Code::Manifest, "{field}");
        // Reported as a flag, not as the length error of the display-name rule (round 2 review).
        assert_eq!(error.detail, format!("{field}: flags are not allowed"));
    }
}

/// A theme installed before the flag rule, rewritten on disk as the old rules let it be: the
/// files still verify, and what verify, list and export hand out has no flag (round 2 review).
#[test]
fn installed_themes_lose_their_flags_when_loaded() {
    // Escaped on purpose: regional indicators that name no country, and crossed flags.
    const FLAG: &str = "\u{1F1E6}\u{1F1E6}";
    let dir = temp_dir("installed_flags");
    let clean: Value = serde_json::from_str(&default_theme_json("old_theme", "舊主題").unwrap()).unwrap();
    let code = encode_share_code(&serde_json::to_vec(&clean).unwrap()).unwrap();
    let id = serde_json::from_str::<Value>(&install_code(&code, &dir).unwrap()).unwrap()["id"].as_str().unwrap().to_string();
    let theme_path = dir.join(&id).join("theme.json");
    let unflagged: Value = serde_json::from_slice(&fs::read(&theme_path).unwrap()).unwrap();
    assert_eq!(verify_installed(&dir, &id).unwrap().theme, unflagged, "a theme without flags comes back as stored");

    let mut old = unflagged.clone();
    old["layout"]["quickMarks"] = json!(["，", FLAG, "。", "\u{1F38C}"]);
    old["meta"]["name"] = json!(format!("{FLAG}主題"));
    old["meta"]["author"] = json!(format!("喵{FLAG}"));
    old["keycap"]["overrides"] = json!({
        "space": {"label": FLAG},
        "return": {"label": FLAG, "fill": "#FFFFFF"},
        "shift": {"label": "喵"},
    });
    let old_bytes = serde_json::to_vec(&old).unwrap();
    fs::write(&theme_path, &old_bytes).unwrap();
    let integrity_path = dir.join(&id).join("integrity.json");
    let mut integrity: Value = serde_json::from_slice(&fs::read(&integrity_path).unwrap()).unwrap();
    for file in integrity["files"].as_array_mut().unwrap() {
        if file["n"] == "theme.json" {
            file["len"] = json!(old_bytes.len());
            file["sha256"] = json!(hex_encode(&sha256(&old_bytes)));
        }
    }
    fs::write(&integrity_path, serde_json::to_vec(&integrity).unwrap()).unwrap();

    let verified = verify_installed(&dir, &id).unwrap();
    assert_eq!(verified.name, "自訂主題");
    assert_eq!(verified.author, None);
    let theme = &verified.theme;
    assert_eq!(theme["layout"]["quickMarks"], json!(["，", "。"]));
    assert_eq!(theme["meta"]["name"], "自訂主題");
    assert!(theme["meta"].get("author").is_none());
    assert_eq!(theme["keycap"]["overrides"], json!({"return": {"fill": "#FFFFFF"}, "shift": {"label": "喵"}}));
    assert!(!contains_flag(&serde_json::to_string(theme).unwrap()));
    assert_eq!(fs::read(&theme_path).unwrap(), old_bytes, "the stored file is not rewritten");
    // What the cleanup returns is still a valid theme.
    validate_and_rewrite(&serde_json::to_vec(theme).unwrap(), &[]).unwrap();

    let summary: Value = serde_json::from_str(&verify_installed_json(&dir, &id).unwrap()).unwrap();
    assert_eq!(summary["name"], "自訂主題");
    assert!(summary.get("author").is_none());
    assert!(!contains_flag(&summary.to_string()));
    let listed: Value = serde_json::from_str(&list_installed_json(&dir).unwrap()).unwrap();
    assert_eq!(listed["themes"][0]["name"], "自訂主題");
    assert!(!contains_flag(&listed.to_string()));

    // Export used to fail validation on the flagged quick marks; now it shares the cleaned theme.
    let package = export_installed(&dir, &id).unwrap();
    let unpacked = unpack_theme(&package).unwrap();
    let shared: Value = serde_json::from_slice(&unpacked.files.iter().find(|(n, _)| n == "theme.json").unwrap().1).unwrap();
    assert_eq!(shared["layout"]["quickMarks"], json!(["，", "。"]));
    assert!(!contains_flag(&shared.to_string()));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn local_store_install_verify_tamper_export_list_remove_and_cap() {
    let dir = temp_dir("store");
    let stage = temp_dir("stage");

    // 1. Install via staged directory with background PNG.
    let mut v: Value = serde_json::from_str(&default_theme_json("cloud_sky", "雲端晴空").unwrap()).unwrap();
    v["surface"]["background"] = json!({
        "image": "sky_bg", "fit": "cover", "blur": 4.0, "scrimColor": "#FFFFFF", "scrimOpacity": 0.2
    });
    fs::write(stage.join("theme.json"), serde_json::to_vec(&v).unwrap()).unwrap();
    fs::write(stage.join("sky_bg.png"), solid_png(200, 120, [180, 220, 255, 255])).unwrap();

    let installed_json = install_dir(&stage, &dir).unwrap();
    let inst_val: Value = serde_json::from_str(&installed_json).unwrap();
    assert_eq!(inst_val["id"], "cloud_sky");
    assert_eq!(inst_val["hasBinaryAssets"], true);

    // 2. Verify locally (keeps personal photo) & export (strips personal text & photo for zero-risk sharing).
    let verified = verify_installed(&dir, "cloud_sky").unwrap();
    assert_eq!(verified.name, "雲端晴空");
    assert_eq!(verified.files.len(), 2);
    let exported = export_installed(&dir, "cloud_sky").unwrap();
    let dir2 = temp_dir("store2");
    let imported_summary: Value = serde_json::from_str(&install_package(&exported, &dir2).unwrap()).unwrap();
    let shared_id = imported_summary["id"].as_str().unwrap();
    assert!(shared_id.starts_with("shared_"));
    assert!(imported_summary["name"].as_str().unwrap().starts_with("自訂主題 #"));
    assert_eq!(verify_installed(&dir2, shared_id).unwrap().files.len(), 1);

    // 3. Install via share code & list.
    let code = encode_share_code(default_theme_json("mint_tea", "薄荷茶").unwrap().as_bytes()).unwrap();
    let code_inst: Value = serde_json::from_str(&install_code(&code, &dir).unwrap()).unwrap();
    let code_id = code_inst["id"].as_str().unwrap();
    assert!(code_id.starts_with("shared_"));
    let listed: Value = serde_json::from_str(&list_installed_json(&dir).unwrap()).unwrap();
    assert_eq!(listed["themes"].as_array().unwrap().len(), 2);

    // 4. Tampering with a file on disk must be detected by verify_installed.
    fs::write(dir.join(code_id).join("extra.png"), b"sneaky").unwrap();
    assert_eq!(verify_installed(&dir, code_id).unwrap_err().code, Code::Tampered);

    // 5. Remove works and second remove reports NotInstalled.
    remove_installed(&dir, code_id).unwrap();
    assert_eq!(remove_installed(&dir, code_id).unwrap_err().code, Code::NotInstalled);

    // 6. Enforce MAX_UGC_INSTALLED (32) cap (using distinct palette colors so anonymized hashes differ).
    let cap_dir = temp_dir("cap");
    for i in 0..MAX_UGC_INSTALLED {
        let id = format!("theme_{i:02}");
        let mut tv: Value = serde_json::from_str(&default_theme_json(&id, &id).unwrap()).unwrap();
        tv["layout"]["keyGap"] = json!(2.0 + (i as f64) * 0.2);
        let code = encode_share_code(&serde_json::to_vec(&tv).unwrap()).unwrap();
        install_code(&code, &cap_dir).unwrap();
    }
    // Reinstalling an existing design is allowed (update in place with same deterministic hash ID).
    let mut update_v: Value = serde_json::from_str(&default_theme_json("theme_00", "Updated").unwrap()).unwrap();
    update_v["layout"]["keyGap"] = json!(2.0);
    let update_code = encode_share_code(&serde_json::to_vec(&update_v).unwrap()).unwrap();
    install_code(&update_code, &cap_dir).unwrap();
    // Adding a 33rd distinct design is refused with TooManySkins.
    let mut extra_v: Value = serde_json::from_str(&default_theme_json("theme_32", "Overflow").unwrap()).unwrap();
    extra_v["layout"]["keyGap"] = json!(9.8);
    let extra_code = encode_share_code(&serde_json::to_vec(&extra_v).unwrap()).unwrap();
    assert_eq!(install_code(&extra_code, &cap_dir).unwrap_err().code, Code::TooManySkins);

    let _ = fs::remove_dir_all(&dir);
    let _ = fs::remove_dir_all(&dir2);
    let _ = fs::remove_dir_all(&stage);
    let _ = fs::remove_dir_all(&cap_dir);
}

/// What `import_slot` hands out is byte for byte what the install writes, so an app can tell its untouched copy from one
/// the user saved over, and the import goes beside the latter.
#[test]
fn an_import_installs_beside_the_copy_the_user_edited() {
    use meowpuut_skin::ugc_package::{import_slot, inspect_package_summary, read_ai_text, InstalledCopy};

    let dir = temp_dir("slot");
    let install = |theme_json: &str| {
        let stage = temp_dir("slot-stage");
        fs::write(stage.join("theme.json"), theme_json).unwrap();
        install_dir(&stage, &dir).unwrap();
        fs::remove_dir_all(stage).unwrap();
    };
    let on_disk = |id: &str| fs::read_to_string(dir.join(id).join("theme.json")).unwrap();
    let code = encode_share_code(default_theme_json("sakura_milk", "櫻花奶茶").unwrap().as_bytes()).unwrap();
    let import = read_ai_text(&code).unwrap();

    let first = import_slot(&import, None, None, &[]).unwrap();
    install(&first.theme_json);
    assert_eq!(on_disk(&first.id), first.theme_json);
    let installed = [InstalledCopy { id: &first.id, theme_json: &on_disk(&first.id), program: None }];
    assert!(import_slot(&import, None, None, &installed).unwrap().reuse);

    // Saved from the Studio under its own id, with another key opacity.
    let mut edited: Value = serde_json::from_str(&first.theme_json).unwrap();
    edited["keycap"]["opacity"] = json!(0.5);
    install(&edited.to_string());
    let edited = on_disk(&first.id);
    let second = import_slot(&import, None, None, &[InstalledCopy { id: &first.id, theme_json: &edited, program: None }]).unwrap();
    assert!(!second.reuse && second.id != first.id);
    install(&second.theme_json);
    assert_eq!((on_disk(&first.id), on_disk(&second.id)), (edited, second.theme_json));

    // A package's theme, as it is inspected, goes to the slot its install would take.
    let (package, _) = pack_theme(default_theme_json("sakura_milk", "櫻花奶茶").unwrap().as_bytes(), &[]).unwrap();
    let inspected: Value = serde_json::from_str(&inspect_package_summary(&package).unwrap()).unwrap();
    let theme = validate_and_rewrite(inspected["theme"].to_string().as_bytes(), &[]).unwrap();
    assert_eq!(import_slot(&theme, None, None, &[]).unwrap().id, first.id);
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn ai_vector_layers_key_overrides_safety_gate_and_zero_text_zero_media_sharing() {
    use meowpuut_skin::ugc_package::{
        import_ai_text_capped, inspect_package_summary, install_package_strip_background_capped,
    };

    let dir = temp_dir("ai_v21");
    let mut val: Value = serde_json::from_str(&default_theme_json("gameboy_atomic", "透明紫掌機").unwrap()).unwrap();
    val["surface"]["layers"] = json!([
        {"kind": "grid", "spacing": 0.08, "strokeWidth": 0.75, "color": "#8B5CF6", "opacity": 0.16},
        {"kind": "radialGlow", "x": 0.82, "y": 0.14, "radius": 0.35, "color": "#EC4899", "opacity": 0.32},
        {"kind": "starfield", "count": 24, "seed": 7, "color": "#E9D5FF", "opacity": 0.55},
        {"kind": "wave", "y": 0.78, "amplitude": 0.05, "frequency": 2.0, "color": "#A855F7", "opacity": 0.25}
    ]);
    val["surface"]["material"] = json!("holographic");
    val["keycap"]["shape"] = json!("bevel");
    val["keycap"]["overrides"] = json!({
        "return": {"fill": "#DB2777", "fill2": "#BE185D", "text": "#FFFFFF", "glow": "#F472B6", "label": "發射!"},
        "space": {"fill": "#6D28D9", "text": "#FFFFFF", "cornerRadius": 14.0, "label": "喵星掌機"}
    });
    val["effects"]["pressEffect"] = json!({
        "kind": "neonBurst", "color": "#DB2777", "darkColor": "#F472B6", "intensity": 1.2, "durationMs": 280
    });

    // 1. Import from Markdown-fenced external AI response with conversational wrapper.
    let ai_reply = format!("這是我幫你設計的復古掌機主題：\n```json\n{}\n```\n希望你喜歡！", val);
    let installed = import_ai_text_capped(&ai_reply, &dir, 256 * 1024).unwrap();
    let inst_val: Value = serde_json::from_str(&installed).unwrap();
    assert_eq!(inst_val["id"], "gameboy_atomic");
    assert_eq!(inst_val["theme"]["surface"]["material"], "holographic");
    assert_eq!(inst_val["theme"]["surface"]["layers"].as_array().unwrap().len(), 4);
    assert_eq!(inst_val["theme"]["keycap"]["shape"], "bevel");
    assert_eq!(inst_val["theme"]["keycap"]["overrides"]["return"]["fill"], "#DB2777");
    assert_eq!(inst_val["theme"]["keycap"]["overrides"]["space"]["label"], "喵星掌機");
    assert_eq!(inst_val["theme"]["effects"]["pressEffect"]["kind"], "neonBurst");

    // 1b. Exporting/sharing MUST strip local custom keycap labels while keeping colors, materials & pressEffect!
    let shared_code = encode_share_code(&serde_json::to_vec(&val).unwrap()).unwrap();
    let shared_decoded = decode_share_code(&shared_code).unwrap();
    let shared_theme: Value = serde_json::from_slice(&shared_decoded.files.iter().find(|(n, _)| n == "theme.json").unwrap().1).unwrap();
    assert_eq!(shared_theme["surface"]["material"], "holographic");
    assert_eq!(shared_theme["effects"]["pressEffect"]["kind"], "neonBurst");
    assert_eq!(shared_theme["keycap"]["overrides"]["return"]["fill"], "#DB2777");
    assert!(shared_theme["keycap"]["overrides"]["return"].get("label").is_none());
    assert!(shared_theme["keycap"]["overrides"]["space"].get("label").is_none());

    // 2. Hardened anti-bypass safety gate rejects URLs, obfuscated NSFW (zero-width, leet, separators),
    //    solicitation, profanity, long numbers, text or suggestive emoji in quickMarks, and freeform paths.
    for bad_name in [
        "加微信12345678",
        "免費領 https://a.com",
        "色\u{200B}情主題",
        "約/炮專屬",
        "p.0.r.n theme",
        "h-3-n-t-a-1",
        "加Ｑ群99887766",
        "fuck theme",
    ] {
        let mut bad = val.clone();
        bad["meta"]["name"] = json!(bad_name);
        assert_eq!(
            validate_and_rewrite(&serde_json::to_vec(&bad).unwrap(), &[]).unwrap_err().code,
            Code::Manifest,
            "must reject unsafe name: {bad_name}"
        );
    }
    for bad_qm in [json!(["，", "廣告", "。"]), json!(["，", "🍆", "。"]), json!(["🔞"])] {
        let mut bad_marks = val.clone();
        bad_marks["layout"]["quickMarks"] = bad_qm;
        assert_eq!(
            validate_and_rewrite(&serde_json::to_vec(&bad_marks).unwrap(), &[]).unwrap_err().code,
            Code::Manifest
        );
    }
    // Reject freeform path primitive, text primitive, opacity > 0.65, and > 8 discrete shapes.
    for bad_layers in [
        json!([{"kind": "path", "points": [[0.1, 0.2], [0.5, 0.1]], "color": "#FFFFFF", "opacity": 0.2}]),
        json!([{"kind": "text", "color": "#FFFFFF", "opacity": 0.5}]),
        json!([{"kind": "circle", "x": 0.5, "y": 0.5, "radius": 0.2, "color": "#FFFFFF", "opacity": 0.9}]),
        json!((0..9).map(|i| json!({"kind": "circle", "x": 0.1 * (i as f64), "y": 0.5, "radius": 0.05, "color": "#FFFFFF", "opacity": 0.3})).collect::<Vec<_>>()),
    ] {
        let mut bad_layer = val.clone();
        bad_layer["surface"]["layers"] = bad_layers;
        assert_eq!(
            validate_and_rewrite(&serde_json::to_vec(&bad_layer).unwrap(), &[]).unwrap_err().code,
            Code::Manifest
        );
    }

    // 3. Zero-text, zero-media import: even a hand-crafted package with sender text + photo
    //    is unconditionally anonymized to neutral placeholder name/id and zero binary assets!
    let mut with_bg = val.clone();
    with_bg["meta"]["id"] = json!("sender_secret_id");
    with_bg["meta"]["name"] = json!("陌生人私夾標題");
    with_bg["meta"]["author"] = json!("StrangerName");
    with_bg["surface"]["background"] = json!({
        "image": "stranger_bg", "fit": "cover", "blur": 4.0, "scrimColor": "#000000", "scrimOpacity": 0.3
    });
    let bg_png = solid_png(120, 80, [20, 30, 40, 255]);
    let (pkg, _) = pack_theme(&serde_json::to_vec(&with_bg).unwrap(), &[("stranger_bg.png", &bg_png)]).unwrap();
    let inspected: Value = serde_json::from_str(&inspect_package_summary(&pkg).unwrap()).unwrap();
    assert_eq!(inspected["hasBackground"], true);
    assert!(inspected["name"].as_str().unwrap().starts_with("自訂主題 #"));

    let stripped: Value = serde_json::from_str(&install_package_strip_background_capped(&pkg, &dir, 256 * 1024).unwrap()).unwrap();
    let shared_id = stripped["id"].as_str().unwrap();
    assert!(shared_id.starts_with("shared_"));
    assert!(stripped["name"].as_str().unwrap().starts_with("自訂主題 #"));
    assert!(stripped["theme"]["meta"].get("author").is_none());
    assert_eq!(stripped["hasBinaryAssets"], false);
    assert!(stripped["theme"]["surface"].get("background").is_none());
    assert!(!dir.join(shared_id).join("stranger_bg.png").exists());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn meow_script_dsl_lossless_roundtrip_zero_text_and_three_in_one_import() {
    use meowpuut_skin::ugc_package::{decode_meow_script, encode_meow_script, import_ai_text_capped};
    use meowpuut_skin::ugc_safety::AI_THEME_PROMPT_TEMPLATE;

    // 1. Construct a richly featured theme exercising every pure-design Schema v2.1 field
    //    plus local-only name/author/keycap labels/background that MUST be stripped.
    let mut val: Value = serde_json::from_str(&default_theme_json("local_secret", "私密主題名").unwrap()).unwrap();
    val["meta"]["author"] = json!("MyRealName");
    val["meta"]["base"] = json!("pixel");
    val["surface"]["material"] = json!("leather");
    val["surface"]["materialStrength"] = json!(1.25);
    val["surface"]["glassShape"] = json!("wave");
    val["surface"]["glassStrength"] = json!("vivid");
    val["surface"]["background"] = json!({
        "image": "private_photo", "fit": "cover", "blur": 6.0, "scrimColor": "#000000", "scrimOpacity": 0.3
    });
    val["surface"]["layers"] = json!([
        {"kind": "radialGlow", "x": 0.85, "y": 0.15, "radius": 0.42, "color": "#E06B58", "darkColor": "#FF917A", "opacity": 0.25, "anim": "breathe"},
        {"kind": "circle", "x": 0.2, "y": 0.3, "radius": 0.08, "strokeWidth": 1.5, "color": "#B82E1F", "opacity": 0.22},
        {"kind": "roundedRect", "x": 0.06, "y": 0.06, "w": 0.88, "h": 0.88, "radius": 0.05, "strokeWidth": 1.2, "color": "#8F2217", "opacity": 0.18},
        {"kind": "line", "x1": 0.05, "y1": 0.22, "x2": 0.95, "y2": 0.22, "strokeWidth": 1.0, "color": "#B82E1F", "opacity": 0.2},
        {"kind": "wave", "y": 0.8, "amplitude": 0.05, "frequency": 2.5, "phase": 1.2, "color": "#C4A98A", "opacity": 0.2},
        {"kind": "dots", "spacing": 0.07, "dotRadius": 1.5, "color": "#344E41", "opacity": 0.18},
        {"kind": "grid", "spacing": 0.085, "strokeWidth": 0.75, "color": "#232A1F", "darkColor": "#5E8B3E", "opacity": 0.15},
        {"kind": "starfield", "count": 28, "seed": 77, "color": "#E9D5FF", "opacity": 0.45},
        {"kind": "aurora", "y": 0.3, "amplitude": 0.14, "frequency": 1.8, "speed": 0.9, "color": "#38BDF8", "darkColor": "#22D3EE", "opacity": 0.35, "anim": "drift"},
        {"kind": "caustics", "spacing": 0.11, "speed": 1.1, "color": "#7DD3FC", "opacity": 0.28},
        {"kind": "shimmer", "angle": 28.0, "width": 0.2, "speed": 0.75, "color": "#FFFFFF", "opacity": 0.2},
        {"kind": "bokeh", "count": 14, "seed": 19, "speed": 0.65, "color": "#FDE68A", "opacity": 0.3, "anim": "pulse"},
        {"kind": "scanlines", "spacing": 0.03, "strokeWidth": 1.0, "color": "#10B981", "opacity": 0.16},
        {"kind": "repeatBars", "orientation": "vertical", "count": 16, "x": 0.07, "y": 0.02, "w": 0.86, "h": 0.96, "strokeWidth": 2.5, "metallic": true, "color": "#8C93A0", "darkColor": "#636A77", "opacity": 0.5, "anim": "keyReactive"}
    ]);
    val["palette"]["light"]["deck"] = json!(["#F7EFE2", "#EFE0CE", "#E4D1B9"]);
    val["palette"]["light"]["deckAngle"] = json!(135.0);
    val["keycap"]["shape"] = json!("circle");
    val["keycap"]["rim"] = json!("chrome");
    val["keycap"]["profile"] = json!("concave");
    val["keycap"]["cornerRadius"] = json!(6.0);
    val["keycap"]["opacity"] = json!(0.92);
    val["keycap"]["shadow"] = json!(0.45);
    val["keycap"]["borderWidth"] = json!(1.25);
    val["keycap"]["pressStyle"] = json!("stepped");
    val["keycap"]["overrides"] = json!({
        "return": {"fill": "#B82E1F", "fill2": "#8F2217", "text": "#FFFFFF", "glow": "#FF917A", "cornerRadius": 10.0, "label": "送出!"},
        "space": {"fill": "#EAE0D0", "border": "#C4A98A", "label": "不可洩露"}
    });
    val["effects"]["keyPopups"] = json!(false);
    val["effects"]["particles"] = json!({
        "kind": "sparkle", "density": 1.15,
        "light": ["#B82E1F", "#E06B58", "#F4B3A4"],
        "dark": ["#FF917A", "#FFD1C7"]
    });
    val["effects"]["pressEffect"] = json!({
        "kind": "neonBurst", "color": "#B82E1F", "darkColor": "#FF917A", "intensity": 1.25, "durationMs": 320
    });
    val["effects"]["keyLight"] = json!({
        "kind": "barStrike", "color": "#D6DCE5", "darkColor": "#F8FAFC", "intensity": 1.2, "decayMs": 420
    });
    val["effects"]["triggers"] = json!({
        "onReturn": "carriageSweep", "onSpace": "wideRipple"
    });
    val["effects"]["sound"] = json!({
        "profile": "typewriter", "pitch": 1.05, "volume": 0.85, "returnBell": "ding"
    });
    val["layout"]["keyHeightDelta"] = json!(4);
    val["layout"]["keyGap"] = json!(4.5);
    val["layout"]["rowGap"] = json!(8.5);
    val["layout"]["sideMargin"] = json!(6.0);
    val["layout"]["bottomOffset"] = json!(12.0);
    val["layout"]["bottomRow"] = json!(["symbols", "toggleLang", "comma", "space", "period", "return"]);
    val["layout"]["quickMarks"] = json!(["，", "。", "？", "！"]);
    val["typography"] = json!({
        "fontFamily": "mono", "fontWeight": "semibold", "caseDisplay": "alwaysUpper",
        "keyScale": 1.1, "utilityScale": 0.95, "candidateScale": 1.15
    });
    val["assets"] = json!({"cats": {"seating": "edges"}});

    let script = encode_meow_script(&serde_json::to_vec(&val).unwrap()).unwrap();
    assert!(script.contains("@meow 6.0 base pixel"));
    assert!(script.contains("嚴禁商業售賣"));
    // Zero-text / zero-media guarantee: none of the local-only fields may appear in the script.
    for forbidden in ["私密主題名", "MyRealName", "local_secret", "private_photo", "送出!", "不可洩露"] {
        assert!(!script.contains(forbidden), "script leaked local-only data: {forbidden}");
    }

    // 2. Round-trip equality: MPT2 canonical JSON == @meow canonical JSON!
    let via_code = decode_share_code(&encode_share_code(&serde_json::to_vec(&val).unwrap()).unwrap()).unwrap();
    let via_script = decode_meow_script(&script).unwrap();
    let code_json = &via_code.files.iter().find(|(n, _)| n == "theme.json").unwrap().1;
    let script_json = &via_script.files.iter().find(|(n, _)| n == "theme.json").unwrap().1;
    assert_eq!(
        serde_json::from_slice::<Value>(script_json).unwrap(),
        serde_json::from_slice::<Value>(code_json).unwrap()
    );

    // 3. Chat wrapper + Markdown ```meow fence extraction via BOTH decode_share_code and import_ai_text_capped.
    let wrapped = format!("群友快試試這套免費配方：\n```meow\n{script}\n```\n可以隨便改色碼！");
    let via_share_importer = decode_share_code(&wrapped).unwrap();
    assert_eq!(via_share_importer.id, via_script.id);

    let dir = temp_dir("meow_dsl");
    let imported: Value = serde_json::from_str(&import_ai_text_capped(&wrapped, &dir, 256 * 1024).unwrap()).unwrap();
    assert_eq!(imported["id"], via_script.id);
    assert_eq!(imported["theme"]["surface"]["material"], "leather");
    assert_eq!(imported["theme"]["surface"]["layers"].as_array().unwrap().len(), 14);
    assert_eq!(imported["theme"]["keycap"]["shape"], "circle");
    assert_eq!(imported["theme"]["keycap"]["rim"], "chrome");
    assert_eq!(imported["theme"]["keycap"]["profile"], "concave");
    assert_eq!(imported["theme"]["effects"]["keyLight"]["kind"], "barStrike");
    assert_eq!(imported["theme"]["effects"]["triggers"]["onReturn"], "carriageSweep");
    assert_eq!(imported["theme"]["effects"]["sound"]["profile"], "typewriter");
    assert_eq!(imported["theme"]["effects"]["sound"]["returnBell"], "ding");

    // 4. Built-in AI prompt template's embedded reference @meow script must itself parse & validate cleanly!
    let from_prompt = decode_meow_script(AI_THEME_PROMPT_TEMPLATE).unwrap();
    assert!(from_prompt.id.starts_with("shared_"));

    // 5. Reject attempts to inject local-only label or executable syntax inside @meow script.
    let bad_label = script.replace("glow #FF917A", "label 壞字");
    assert_eq!(decode_meow_script(&bad_label).unwrap_err().code, Code::Malformed);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn meow_v4_shader_sculpt_scene_and_pro_media_stripping() {
    let mut theme: Value = serde_json::from_str(&default_theme_json("horology_v4", "陀飛輪測試").unwrap()).unwrap();
    theme["surface"]["barStyle"] = json!("platen");
    theme["surface"]["shader"] = json!({
        "kind": "liquidGlass", "intensity": 1.1, "speed": 0.8, "scale": 1.25, "tint": "#A8C6DF", "darkTint": "#6B9BC4"
    });
    theme["keycap"]["sculpt"] = json!({
        "depth": 4.5, "skirtColor": "#33363E", "darkSkirtColor": "#1C1E24",
        "lightAngle": 315.0, "legendStyle": "embossed", "ornament": "cornerRivets", "subsurface": 0.45
    });
    theme["effects"]["scene"] = json!({
        "kind": "clockwork", "intensity": 1.2, "reactivity": 1.1, "color": "#C4A46B", "darkColor": "#D4B67B"
    });
    theme["assets"] = json!({
        "cats": {"seating": "perched"},
        "keycapSkin": {"image": "cap_tex", "inset": 10.0},
        "font": {"file": "atelier_font.ttf"},
        "motionBg": {"file": "ocean_loop.gif", "kind": "gif", "scrimOpacity": 0.30}
    });

    // Local pack/unpack + install/verify accepts PNG keycapSkin + >4 MiB CJK TTF font + GIF motionBg.
    let cap_png = solid_png(64, 64, [240, 235, 228, 255]);
    let mut cjk_ttf = vec![0u8; 6 * 1024 * 1024];
    cjk_ttf[..12].copy_from_slice(b"\x00\x01\x00\x00\x00\x0c\x00\x80\x00\x03\x00\x40");
    let fake_gif = b"GIF89a\x01\x00\x01\x00\x00\x00\x00;";
    let theme_bytes = serde_json::to_vec(&theme).unwrap();
    let (pkg, rewritten) = pack_theme(
        &theme_bytes,
        &[
            ("atelier_font.ttf", cjk_ttf.as_slice()),
            ("cap_tex.png", cap_png.as_slice()),
            ("ocean_loop.gif", fake_gif.as_slice()),
        ],
    )
    .unwrap();
    assert!(rewritten.has_binary_assets);
    let unpacked = unpack_theme(&pkg).unwrap();
    assert_eq!(unpacked.files.len(), 4); // theme.json + 3 pro media files
    let tmp_dir = temp_dir("cjk-font");
    let stage_dir = temp_dir("cjk-font-stage");
    fs::write(stage_dir.join("theme.json"), &theme_bytes).unwrap();
    fs::write(stage_dir.join("atelier_font.ttf"), &cjk_ttf).unwrap();
    fs::write(stage_dir.join("cap_tex.png"), &cap_png).unwrap();
    fs::write(stage_dir.join("ocean_loop.gif"), fake_gif.as_slice()).unwrap();
    let dir_summary = install_dir(&stage_dir, &tmp_dir).unwrap();
    assert!(dir_summary.contains("atelier_font.ttf"));
    let inst = meowpuut_skin::ugc_package::install_rewritten(&rewritten, &tmp_dir).unwrap();
    let verified = verify_installed(&tmp_dir, &inst.id).unwrap();
    assert_eq!(verified.files.iter().find(|f| f.name == "atelier_font.ttf").unwrap().len, cjk_ttf.len());
    let _ = fs::remove_dir_all(&stage_dir);
    let _ = fs::remove_dir_all(&tmp_dir);

    // Exporting as @meow 6.0 strips all local-only pro media while preserving shader/sculpt/barStyle/scene losslessly.
    let script = meowpuut_skin::ugc_package::encode_meow_script(&theme_bytes).unwrap();
    assert!(script.contains("@meow 6.0"));
    assert!(script.contains("barStyle: platen"));
    assert!(script.contains("shader: liquidGlass"));
    assert!(script.contains("sculpt: depth 4.5pt"));
    assert!(script.contains("scene: clockwork"));
    assert!(!script.contains("atelier_font") && !script.contains("ocean_loop") && !script.contains("cap_tex"));

    let decoded = meowpuut_skin::ugc_package::decode_meow_script(&script).unwrap();
    let dec_json: Value = serde_json::from_slice(&decoded.files.iter().find(|(n, _)| n == "theme.json").unwrap().1).unwrap();
    assert_eq!(dec_json["surface"]["barStyle"], "platen");
    assert_eq!(dec_json["surface"]["shader"]["kind"], "liquidGlass");
    assert_eq!(dec_json["keycap"]["sculpt"]["depth"], 4.5);
    assert_eq!(dec_json["keycap"]["sculpt"]["ornament"], "cornerRivets");
    assert_eq!(dec_json["effects"]["scene"]["kind"], "clockwork");
    assert!(dec_json["assets"].get("keycapSkin").is_none());
    assert!(dec_json["assets"].get("font").is_none());
    assert!(dec_json["assets"].get("motionBg").is_none());
}

#[test]
fn meow_v5_rigs_roundtrip_and_custom_shader_sandbox_validation() {
    let mut theme: Value = serde_json::from_str(&default_theme_json("reel_studio_v5", "黑金盤帶").unwrap()).unwrap();
    theme["effects"]["rigs"] = json!([
        {"kind": "tapeReel", "bind": "tapCount", "x": 0.27, "y": 0.44, "scale": 1.05, "gain": 1.0, "color": "#C9A96E", "darkColor": "#D6B77C", "opacity": 0.48},
        {"kind": "tapeReel", "bind": "tapCount", "x": 0.73, "y": 0.44, "scale": 1.05, "gain": -1.25, "color": "#C9A96E", "darkColor": "#D6B77C", "opacity": 0.48},
        {"kind": "eqBars", "bind": "wpm", "x": 0.50, "y": 0.82, "scale": 1.15, "gain": 1.3, "color": "#D97742", "opacity": 0.42},
        {"kind": "gaugeDial", "bind": "combo", "x": 0.18, "y": 0.22, "scale": 0.85, "gain": 1.1, "color": "#E2C48D", "opacity": 0.38}
    ]);
    theme["assets"] = json!({
        "customShader": {
            "code": "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {\n  float d = distance(uv, hitUV);\n  float wave = sin(d * 28.0 - time * 3.5) * exp(-d * 4.0) * (0.3 + 0.7 * wpm);\n  return float4(accent * max(wave, 0.0), 0.35);\n}",
            "opacity": 0.75
        }
    });

    // 1. Local validation accepts portable meowShader + rigs.
    let raw_bytes = serde_json::to_vec(&theme).unwrap();
    let local = validate_and_rewrite(&raw_bytes, &[]).unwrap();
    let local_json: Value = serde_json::from_slice(&local.files[0].1).unwrap();
    assert_eq!(local_json["effects"]["rigs"].as_array().unwrap().len(), 4);
    assert_eq!(local_json["assets"]["customShader"]["opacity"], 0.75);

    // 2. Public share formats (@meow 6.0 + MPT2-...) preserve `rigs` 100% losslessly while stripping `assets.customShader`!
    let script = meowpuut_skin::ugc_package::encode_meow_script(&raw_bytes).unwrap();
    assert!(script.contains("@meow 6.0"));
    assert!(script.contains("rigs {"));
    assert!(script.contains("tapeReel bind tapCount at 73% 44% scale 1.05x gain -1.25x #C9A96E / #D6B77C @ 48%"));
    assert!(!script.contains("meowShader"));

    let via_script = meowpuut_skin::ugc_package::decode_meow_script(&script).unwrap();
    let via_code = decode_share_code(&encode_share_code(&raw_bytes).unwrap()).unwrap();
    let script_val: Value = serde_json::from_slice(&via_script.files[0].1).unwrap();
    let code_val: Value = serde_json::from_slice(&via_code.files[0].1).unwrap();
    assert_eq!(script_val, code_val);
    assert_eq!(script_val["effects"]["rigs"].as_array().unwrap().len(), 4);
    assert_eq!(script_val["effects"]["rigs"][1]["gain"], -1.25);
    assert!(script_val.get("assets").is_none());

    // 3. Reject unsafe shader tokens (#include / preprocessor '#', unbounded while, texture sampling).
    for bad_shader in [
        "#include <metal_stdlib>\nfloat4 meowShader() { return float4(0.0); }",
        "float4 meowShader(float2 uv) { while (true) {} return float4(0.0); }",
        "float4 meowShader(sampler2D tex, float2 uv) { return texture(tex, uv); }",
    ] {
        let mut bad = theme.clone();
        bad["assets"]["customShader"]["code"] = json!(bad_shader);
        assert_eq!(
            validate_and_rewrite(&serde_json::to_vec(&bad).unwrap(), &[]).unwrap_err().code,
            Code::Manifest,
            "must reject unsafe shader: {bad_shader}"
        );
    }
}

#[test]
fn lenient_ai_and_meow_dsl_normalization_accepts_llm_variants() {
    use meowpuut_skin::ugc_package::{decode_meow_script, import_ai_text_capped};

    // Real-world LLM @meow output with `sans`, `autoCap`, `//` comments, `#RGB` hex, single palette,
    // out-of-range numbers, bare `particles: none`, missing `toggleLang` slot, and low contrast.
    let messy_ai_script = r#"
@meow 5.0
// AI generated retro studio theme
surface {
  material: brushedMetal 180%
  glass: pill strong
  barStyle: island
  shader: glass 2.2x speed 0.8 scale 3.5 #FFF / #8899AAFF
}
palette {
  deck: #1E2 -> #111 @ 180deg
  bar: #1A1B1E ink #202124
  pill: #C4512D
  keys: #242529 util #1D1E22 text #28292D border #555 accent #C4512D
}
keycap {
  style: shape superellipse rim gold profile dished r 24px opacity 120% shadow 90% border 4pt press bounce
  sculpt: depth 14pt skirt #111 light 315 legend engraved ornament rivets subsurface 130%
}
layers {
  glow at 50% 30% r 80% #FFF @ 92% anim breath
}
rigs {
  gauge bind speed at 25% 40% scale 3.0x gain 5.0x #C9A96E @ 95%
}
effects {
  popups: true
  press: halo 0.3s 1.8x #F80
  particles: none
  sound: clicky pitch 1.9x vol 120% bell ring
  cats: corners
}
layout {
  metrics: height +18px gap 1pt / 20pt margin 24pt bottom 50pt
  row: 123 space enter
}
type {
  font: sans regular autoCap scale 96% / 72% / 140%
}
"#;

    let decoded = decode_meow_script(messy_ai_script).expect("lenient @meow script must succeed");
    let canonical: Value = serde_json::from_slice(&decoded.files[0].1).unwrap();
    assert_eq!(canonical["typography"]["fontFamily"], "system");
    assert_eq!(canonical["typography"]["fontWeight"], "regular");
    assert_eq!(canonical["typography"]["caseDisplay"], "auto");
    assert_eq!(canonical["typography"]["keyScale"], 0.96);
    assert_eq!(canonical["typography"]["utilityScale"], 0.8);
    assert_eq!(canonical["typography"]["candidateScale"], 1.25);
    assert_eq!(canonical["surface"]["material"], "metal");
    assert_eq!(canonical["surface"]["barStyle"], "liquidIsland");
    assert_eq!(canonical["surface"]["shader"]["kind"], "liquidGlass");
    assert_eq!(canonical["keycap"]["shape"], "squircle");
    assert_eq!(canonical["keycap"]["rim"], "chrome");
    assert_eq!(canonical["keycap"]["profile"], "concave");
    assert_eq!(canonical["keycap"]["sculpt"]["depth"], 8.0);
    assert_eq!(canonical["keycap"]["sculpt"]["legendStyle"], "debossed");
    assert_eq!(canonical["keycap"]["sculpt"]["ornament"], "cornerRivets");
    assert_eq!(canonical["effects"]["rigs"][0]["kind"], "gaugeDial");
    assert_eq!(canonical["effects"]["rigs"][0]["bind"], "wpm");
    assert_eq!(canonical["layout"]["bottomRow"], json!(["symbols", "toggleLang", "space", "return"]));

    // Partial AI JSON with synonyms and omitted sections must also import cleanly.
    let dir = temp_dir("lenient_json");
    let partial_json = r#"```json
    {
      "meta": {"name": "極簡留白"},
      "surface": {"material": "porcelain"},
      "typography": {"fontFamily": "sans-serif", "fontWeight": "bold", "caseDisplay": "autoCap"}
    }
    ```"#;
    let res = import_ai_text_capped(partial_json, &dir, 256 * 1024).expect("partial AI JSON must succeed");
    let res_val: Value = serde_json::from_str(&res).unwrap();
    assert_eq!(res_val["theme"]["surface"]["material"], "enamel");
    assert_eq!(res_val["theme"]["typography"]["fontFamily"], "system");
    assert_eq!(res_val["theme"]["typography"]["fontWeight"], "semibold");
    assert_eq!(res_val["theme"]["typography"]["caseDisplay"], "auto");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn meow_v6_dual_shaders_spatial_motifs_artisan_kinematics_scale_and_circadian() {
    use meowpuut_skin::ugc_package::{decode_meow_script, encode_meow_script};

    let mut theme: Value = serde_json::from_str(&default_theme_json("celadon_v6", "宋韻天青").unwrap()).unwrap();
    theme["surface"]["circadian"] = json!({
        "enabled": true,
        "warmthShift": 0.55,
        "dawnTint": "#FDE2E4",
        "noonTint": "#E0F2FE",
        "duskTint": "#FED7AA",
        "nightTint": "#1E293B"
    });
    theme["surface"]["motifs"] = json!([
        {"kind": "mountainRange", "x": 0.5, "y": 0.8, "scale": 1.35, "rotation": 0.0, "color": "#7FA3A0", "darkColor": "#385759", "opacity": 0.30},
        {"kind": "compassRose", "x": 0.82, "y": 0.22, "scale": 0.85, "rotation": -15.0, "color": "#C9A96E", "opacity": 0.36}
    ]);
    theme["surface"]["deckShader"] = json!({
        "opacity": 0.65,
        "code": "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {\n  float acc = 0.0;\n  for (int i = 0; i < 3; ++i) {\n    acc += sin(uv.x * (4.0 + float(i)) + time * 0.5) * 0.15;\n  }\n  return float4(clamp(accent * (0.3 + acc), 0.0, 1.0), 0.35);\n}"
    });
    theme["keycap"]["spatial"] = json!({
        "gradientMode": "horizontal",
        "gradientColors": ["#E0F2FE", "#FDE68A", "#FECDD3"],
        "darkGradientColors": ["#1E3A5F", "#422006", "#4C0519"],
        "gradientStrength": 0.72,
        "zoneRule": "checkerboard",
        "zoneFill": "#FFFDF7",
        "darkZoneFill": "#27272A",
        "jitterAngle": 1.2,
        "jitterRadius": 1.5,
        "handDrawn": "pencilDouble"
    });
    theme["keycap"]["artisan"] = json!({
        "space": {"motif": "mountainRange", "accent": "#5B8A86", "darkAccent": "#7DB3AE", "resinDepth": 0.82},
        "return": {"motif": "pawSeal", "accent": "#C4512D", "resinDepth": 0.70}
    });
    theme["keycap"]["capShader"] = json!({
        "opacity": 0.45,
        "code": "float4 meowCapShader(float2 keyUV, float2 deckUV, float time, float pressAge, float isUtil, float3 keyColor, float3 accent) {\n  float crack = abs(sin(deckUV.x * 24.0 + cos(deckUV.y * 19.0)));\n  float line = 1.0 - smoothstep(0.0, 0.08, crack);\n  return float4(mix(keyColor, accent, line * 0.4), 0.45);\n}"
    });
    theme["effects"]["sound"] = json!({
        "profile": "glass",
        "pitch": 1.05,
        "volume": 0.84,
        "returnBell": "chime",
        "scaleMode": "guzheng",
        "attack": "pluck",
        "resonance": "porcelain"
    });
    theme["effects"]["kinematics"] = json!({
        "stiffness": 220.0,
        "damping": 0.48,
        "sinkDepth": 3.2,
        "neighborRipple": 0.65,
        "edgeTilt": 4.2
    });

    // 1. Lossless roundtrip across BOTH @meow 6.0 script (including nested shader braces) and MPT2-... share code!
    let raw_bytes = serde_json::to_vec(&theme).unwrap();
    let script = encode_meow_script(&raw_bytes).unwrap();
    assert!(script.contains("@meow 6.0"));
    assert!(script.contains("deckShader @ 65% {"));
    assert!(script.contains("capShader @ 45% {"));
    assert!(script.contains("motifs {"));
    assert!(script.contains("spatial: gradient horizontal"));
    assert!(script.contains("artisan space { motif mountainRange"));
    assert!(script.contains("scale guzheng attack pluck body porcelain"));
    assert!(script.contains("kinematics: stiffness 220 damping 0.48 sink 3.2pt ripple 65% tilt 4.2deg"));

    let via_script = decode_meow_script(&script).unwrap();
    let via_code = decode_share_code(&encode_share_code(&raw_bytes).unwrap()).unwrap();
    let script_val: Value = serde_json::from_slice(&via_script.files[0].1).unwrap();
    let code_val: Value = serde_json::from_slice(&via_code.files[0].1).unwrap();
    assert_eq!(script_val, code_val);
    assert_eq!(script_val["keycap"]["spatial"]["handDrawn"], "pencilDouble");
    assert_eq!(script_val["keycap"]["artisan"]["space"]["motif"], "mountainRange");
    assert_eq!(script_val["effects"]["sound"]["scaleMode"], "guzheng");
    assert_eq!(script_val["effects"]["kinematics"]["neighborRipple"], 0.65);
    assert_eq!(script_val["surface"]["circadian"]["warmthShift"], 0.55);

    // 2. LLM GLSL vec2/vec3/vec4 inside @meow 6.0 shader block auto-normalizes cleanly.
    let glsl_variant = script.replace("float3 col", "vec3 col").replace("float2 uv", "vec2 uv");
    assert!(decode_meow_script(&glsl_variant).is_ok());

    // 3. Reject phone-number smuggling (>=7 digits), string literals, orwrong entry signature in shareable shaders.
    for bad_code in [
        "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { float q = 99887766.0; return float4(0.0); }",
        "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { /* \"http\" */ return float4(0.0); }",
        "float4 wrongEntry(float2 uv) { return float4(0.0); }",
    ] {
        let mut bad = theme.clone();
        bad["surface"]["deckShader"]["code"] = json!(bad_code);
        assert_eq!(
            validate_and_rewrite(&serde_json::to_vec(&bad).unwrap(), &[]).unwrap_err().code,
            Code::Manifest
        );
    }
}

#[test]
fn meow_v7_one_key_flappy_stage_and_max_freedom_roundtrip() {
    use meowpuut_skin::ugc_package::{decode_meow_script, encode_meow_script};
    let flappy_script = r#"
@meow 6.0 base pixel

surface {
  material: pixel 85%
  glass: capsule vivid
  deckCorner: square
  deckRadius: 0pt
  barGlass: opacity 90% border 1.5pt
}

palette light {
  deck: #70C5CE -> #B8E994 @ 180deg
  bar: #E8F8F5 ink #1B3B2B / #4A7862
  pill: #F59E0B -> #D97706 text #1C1308
  keys: #FEF3C7 util #FDE68A text #1E293B border #B45309 accent #22C55E
}

palette dark {
  deck: #0F172A -> #1E293B @ 180deg
  bar: #111827 ink #F8FAFC / #94A3B8
  pill: #38BDF8 -> #0284C7 text #082F49
  keys: #1E293B util #0F172A text #F8FAFC border #475569 accent #4ADE80
}

keycap {
  style: shape bevel rim double profile convex r 6 opacity 96% shadow 65% border 1.2pt press stepped
  popup: pixel fill #FEF3C7 / #1E293B text #1E293B / #F8FAFC border #F59E0B scale 115%
  artisan w { motif pawSeal accent #F59E0B / #38BDF8 resin 85% }
  artisan 1 { motif sunburst accent #22C55E / #4ADE80 resin 70% }
  override w { fill #FDE68A -> #F59E0B text #1E293B border #B45309 }
  override 1 { fill #BBF7D0 text #14532D }
}

stage {
  mechanic: customExpr hero mimimo obstacle pipe score on
  physics: gravity 1.1x jump 1.05x speed 1.0x gap 32% spawn 1.0x
  colors: sky #70C5CE / #0F172A accent #FBBF24 / #38BDF8 hazard #22C55E / #4ADE80
  init: x=0.22; y=0.5; vy=0; ox=1.1; oy=0.5
  tick: vy=clamp(vy+1.8*dt,-1.2,1.2); y=y+vy*dt; ox=if(ox<-0.1,1.1,ox-0.48*dt)
  act: vy=-0.62
  hit: abs(x-ox)<0.08 * abs(y-oy)>0.18 + (y>0.95) + (y<0.05)
  goal: ox<0.22 * prevOx>=0.22
}

effects {
  popups: on
  sound: retro8bit pitch 1.08x vol 85% bell ding scale major attack crispClick body woodCavity
  particles: star 0.75x [#FBBF24, #4ADE80] / [#38BDF8, #FDE047]
  cats: perched style pixel scale 115% offset -8%
}

layout {
  deckMode: stageOneKey stage 70%
  metrics: height +2pt gap 4pt / 8pt margin 6pt bottom 4pt
  row: symbols toggleLang space return
  marks: ！ ？
}

type {
  font: pixel semibold alwaysUpper scale 105% / 95% / 100%
}
"#;

    let decoded = decode_meow_script(flappy_script).expect("valid @meow 7.0 flappy script");
    let raw_json = &decoded.files.iter().find(|(n, _)| n == "theme.json").unwrap().1;
    let parsed: Value = serde_json::from_slice(raw_json).unwrap();

    assert_eq!(parsed["layout"]["deckMode"], "stageOneKey");
    assert_eq!(parsed["layout"]["stageRatio"], 0.7);
    assert_eq!(parsed["surface"]["deckRadius"], 0.0);
    assert_eq!(parsed["surface"]["barOpacity"], 0.9);
    assert_eq!(parsed["surface"]["barBorderWidth"], 1.5);
    assert_eq!(parsed["keycap"]["popup"]["shape"], "pixel");
    assert_eq!(parsed["keycap"]["artisan"]["w"]["motif"], "pawSeal");
    assert_eq!(parsed["keycap"]["artisan"]["1"]["motif"], "sunburst");
    assert_eq!(parsed["effects"]["stage"]["mechanic"], "customExpr");
    assert_eq!(parsed["effects"]["stage"]["heroSprite"], "mimimo");
    assert_eq!(parsed["effects"]["stage"]["rules"]["act"], "vy=-0.62");
    assert_eq!(parsed["assets"]["cats"]["style"], "pixel");
    assert_eq!(parsed["assets"]["cats"]["scale"], 1.15);
    assert_eq!(parsed["assets"]["cats"]["offsetX"], -0.08);

    // Roundtrip back out through encode_meow_script AND MPT2-... share code!
    let re_encoded = encode_meow_script(raw_json).unwrap();
    let decoded2 = decode_meow_script(&re_encoded).unwrap();
    let raw_json2 = &decoded2.files.iter().find(|(n, _)| n == "theme.json").unwrap().1;
    assert_eq!(raw_json, raw_json2);

    let share_code = encode_share_code(raw_json).unwrap();
    let decoded_code = decode_share_code(&share_code).unwrap();
    let raw_json3 = &decoded_code.files.iter().find(|(n, _)| n == "theme.json").unwrap().1;
    assert_eq!(raw_json, raw_json3);
}

#[test]
fn b03_b05_b07_shader_signature_es2_loops_precedence_and_contrast_pill() {
    use meowpuut_skin::manifest::{contrast, parse_color};

    let mut base: Value = serde_json::from_str(&default_theme_json("audit_core", "核心校驗").unwrap()).unwrap();
    // B-07: Dreamcore-like bright dark accent (#818CF8, ~2.95:1 on white) must darken to >= 4.5:1.
    base["palette"]["dark"]["accent"] = json!("#818CF8");
    base["palette"]["dark"]["pill"] = json!(["#A5B4FC", "#93C5FD"]);
    base["palette"]["dark"]["pillText"] = json!("#0F172A");

    let valid_deck = "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {\n  float s = 0.0;\n  for (int i = 0; i < 4; i += 2) { s += sin(uv.x + float(i) + time); }\n  for (int j = 2; j > 0; j--) { s += cos(uv.y + float(j)); }\n  return float4(accent * clamp(s, 0.0, 1.0), 0.4);\n}";
    let valid_custom = "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) {\n  return float4(accent * 0.5, 0.5);\n}";
    let valid_cap = "float4 meowCapShader(float2 keyUV, float2 deckUV, float time, float pressAge, float isUtil, float3 keyColor, float3 accent) {\n  return float4(mix(keyColor, accent, 0.25), 0.5);\n}";

    base["surface"]["deckShader"] = json!({"code": valid_deck, "opacity": 0.6});
    base["keycap"]["capShader"] = json!({"code": valid_cap, "opacity": 0.45});
    base["assets"] = json!({"customShader": {"code": valid_custom, "opacity": 0.8}});

    let rewritten = validate_and_rewrite(&serde_json::to_vec(&base).unwrap(), &[]).unwrap();
    let norm: Value = serde_json::from_slice(&rewritten.files[0].1).unwrap();

    // B-05: assets.customShader overrides surface.deckShader once in Core normalization.
    assert!(norm["surface"].get("deckShader").is_none());
    assert_eq!(norm["assets"]["customShader"]["code"], valid_custom);
    // Re-validation must be idempotent.
    let rewritten2 = validate_and_rewrite(&rewritten.files[0].1, &[]).unwrap();
    assert_eq!(rewritten.files[0].1, rewritten2.files[0].1);

    // B-07: contrastPill emitted for both modes and >= 4.5:1 against white.
    for mode in ["light", "dark"] {
        let cp = norm["palette"][mode]["contrastPill"].as_str().expect("contrastPill emitted");
        let rgb = parse_color(cp).expect("valid #RRGGBB contrastPill");
        assert!(contrast(rgb, [255, 255, 255]) >= 4.5, "{mode}.contrastPill {cp} below 4.5:1");
    }
    // Already-dark light pill[1] (#9F2D4E, > 6:1 on white) stays unchanged.
    assert_eq!(norm["palette"]["light"]["contrastPill"], "#9F2D4E");
    // Bright dark accent (#818CF8) had to be darkened.
    assert_ne!(norm["palette"]["dark"]["contrastPill"], "#818CF8");

    // B-03: reject wrong signature arity/type, static/inline, and non-ES2 for loops.
    let bad_deck_shaders = [
        // Wrong arity (7 instead of 8)
        "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float3 accent) { return float4(accent, 0.5); }",
        // Wrong param type (float3 instead of float2 for uv)
        "float4 meowShader(float3 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { return float4(accent, 0.5); }",
        // Forbidden `static`
        "static float helper(float x) { return x; }\nfloat4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { return float4(accent, helper(0.5)); }",
        // Forbidden `inline`
        "inline float helper(float x) { return x; }\nfloat4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { return float4(accent, helper(0.5)); }",
        // Non-constant loop bound
        "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { int n = 3; for (int i = 0; i < n; ++i) {} return float4(accent, 0.5); }",
        // Non-int loop counter
        "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { for (float i = 0.0; i < 3.0; i += 1.0) {} return float4(accent, 0.5); }",
        // Wrong loop direction (infinite)
        "float4 meowShader(float2 uv, float time, float2 hitUV, float hitAge, float wpm, float combo, float tapCount, float3 accent) { for (int i = 0; i < 4; --i) {} return float4(accent, 0.5); }",
    ];
    for code in bad_deck_shaders {
        let mut bad = base.clone();
        bad.as_object_mut().unwrap().remove("assets");
        bad["surface"]["deckShader"]["code"] = json!(code);
        assert_eq!(
            validate_and_rewrite(&serde_json::to_vec(&bad).unwrap(), &[]).unwrap_err().code,
            Code::Manifest,
            "must reject invalid deckShader: {code}"
        );
    }
    // Wrong capShader arity (6 instead of 7)
    let mut bad_cap = base.clone();
    bad_cap.as_object_mut().unwrap().remove("assets");
    bad_cap["keycap"]["capShader"]["code"] = json!(
        "float4 meowCapShader(float2 keyUV, float2 deckUV, float time, float pressAge, float3 keyColor, float3 accent) { return float4(accent, 0.5); }"
    );
    assert_eq!(
        validate_and_rewrite(&serde_json::to_vec(&bad_cap).unwrap(), &[]).unwrap_err().code,
        Code::Manifest
    );
}

#[test]
fn b15_fullwidth_structural_folding_preserves_marks() {
    use meowpuut_skin::ugc_package::decode_meow_script;

    let script = "＠meow　6.0\nsurface　『\n  material：　glass　90％\n  glass：　capsule　balanced\n』\npalette　light　｛\n  deck：　＃F3EBEF　－＞　＃ECE2E8　＠　180deg\n  bar：　＃FBF6F7　ink　＃2B2226　／　＃6E5E65\n  pill：　＃B83B5E　－＞　＃9F2D4E　text　＃FFFFFF\n  keys：　＃FFFFFF　util　＃E5DCE0　text　＃231B1F　border　＃DDD0D6　accent　＃B83B5E\n｝\nlayout　『\n  marks：　，　。　？　！　、\n』\n";
    let decoded = decode_meow_script(script).expect("full-width @meow 6.0 script must parse");
    let norm: Value = serde_json::from_slice(&decoded.files[0].1).unwrap();
    assert_eq!(norm["surface"]["materialStrength"], 0.9);
    assert_eq!(norm["layout"]["quickMarks"], json!(["，", "。", "？", "！", "、"]));
}

#[test]
fn b16_atomic_swap_orphan_restore_and_b17_streaming_hash() {
    let themes_dir = temp_dir("b16_b17_store");
    let stage1 = temp_dir("b16_b17_stage1");
    let stage2 = temp_dir("b16_b17_stage2");

    // B-17: 192 KiB fake TTF (> 3 x 64 KiB chunks) tests streaming SHA-256 across chunks.
    let mut big_font = vec![0x42u8; 192 * 1024];
    big_font[..4].copy_from_slice(&[0x00, 0x01, 0x00, 0x00]);
    let mut v1: Value = serde_json::from_str(&default_theme_json("stream_theme", "流式主題一").unwrap()).unwrap();
    v1["assets"] = json!({"font": {"file": "cjk_font.ttf"}});
    fs::write(stage1.join("theme.json"), serde_json::to_vec(&v1).unwrap()).unwrap();
    fs::write(stage1.join("cjk_font.ttf"), &big_font).unwrap();
    install_dir(&stage1, &themes_dir).unwrap();
    let verified = verify_installed(&themes_dir, "stream_theme").unwrap();
    assert_eq!(verified.name, "流式主題一");

    // Flip 1 byte near the tail (> 128 KiB) and verify streaming hash catches it.
    let font_path = themes_dir.join("stream_theme").join("cjk_font.ttf");
    let mut tampered = fs::read(&font_path).unwrap();
    let tail = tampered.len() - 7;
    tampered[tail] ^= 0x01;
    fs::write(&font_path, &tampered).unwrap();
    assert_eq!(verify_installed(&themes_dir, "stream_theme").unwrap_err().code, Code::Tampered);
    tampered[tail] ^= 0x01;
    fs::write(&font_path, &tampered).unwrap();
    assert!(verify_installed(&themes_dir, "stream_theme").is_ok());

    // B-16: atomic swap replaces installed theme in place cleanly.
    let mut v2: Value = serde_json::from_str(&default_theme_json("stream_theme", "流式主題二").unwrap()).unwrap();
    v2["assets"] = json!({"font": {"file": "cjk_font.ttf"}});
    fs::write(stage2.join("theme.json"), serde_json::to_vec(&v2).unwrap()).unwrap();
    fs::write(stage2.join("cjk_font.ttf"), &big_font).unwrap();
    install_dir(&stage2, &themes_dir).unwrap();
    assert_eq!(verify_installed(&themes_dir, "stream_theme").unwrap().name, "流式主題二");

    // B-16: orphaned `.old-<id>` when `<id>` is missing must be restored by clean_temporaries.
    fs::rename(themes_dir.join("stream_theme"), themes_dir.join(".old-stream_theme")).unwrap();
    assert!(!themes_dir.join("stream_theme").exists());
    let other_code = encode_share_code(default_theme_json("trigger_clean", "觸發清理").unwrap().as_bytes()).unwrap();
    install_code(&other_code, &themes_dir).unwrap();
    assert_eq!(verify_installed(&themes_dir, "stream_theme").unwrap().name, "流式主題二");
    assert!(!themes_dir.join(".old-stream_theme").exists());

    let _ = fs::remove_dir_all(&themes_dir);
    let _ = fs::remove_dir_all(&stage1);
    let _ = fs::remove_dir_all(&stage2);
}

#[test]
fn nine_key_and_grid_override_targets_validate_and_normalize() {
    use meowpuut_skin::ugc_package::decode_meow_script;
    use meowpuut_skin::ugc_schema::is_override_target;

    for target in ["numberPad", "segment", "retype", "r0c0", "r3c2"] {
        assert!(is_override_target(target), "expected valid override target {target}");
    }
    assert!(!is_override_target("spacebar"));
    assert!(!is_override_target("r0c"));
    assert!(!is_override_target("rc0"));

    let mut val: Value = serde_json::from_str(&default_theme_json("nine_key_ov", "九宮格覆寫").unwrap()).unwrap();
    val["keycap"]["overrides"] = json!({
        "symbols": {"fill": "#111111"},
        "numberPad": {"fill": "#222222", "text": "#FFFFFF"},
        "1": {"fill": "#333333"},
        "segment": {"fill": "#444444"},
        "retype": {"fill": "#555555"},
        "r0c1": {"fill": "#666666"}
    });
    let rw = validate_and_rewrite(&serde_json::to_vec(&val).unwrap(), &[]).expect("overrides validate");
    let canonical: Value = serde_json::from_slice(&rw.files.iter().find(|(n, _)| n == "theme.json").unwrap().1).unwrap();
    for target in ["symbols", "numberPad", "1", "segment", "retype", "r0c1"] {
        assert!(canonical["keycap"]["overrides"].get(target).is_some(), "missing {target}");
    }

    let script = "@meow 6.0\nsurface {\n  material: glass 80%\n}\npalette light {\n  deck: #F3EBEF -> #ECE2E8 @ 180deg\n  bar: #FBF6F7 ink #2B2226 / #6E5E65\n  pill: #B83B5E -> #9F2D4E text #FFFFFF\n  keys: #FFFFFF util #E5DCE0 text #231B1F border #DDD0D6 accent #B83B5E\n}\nkeycap {\n  override numberPad { fill #222222 text #FFFFFF }\n  override segment { fill #444444 }\n  override retype { fill #555555 }\n}\n";
    let decoded = decode_meow_script(script).expect("@meow 6.0 9-key overrides decode");
    let norm: Value = serde_json::from_slice(&decoded.files[0].1).unwrap();
    assert_eq!(norm["keycap"]["overrides"]["numberPad"]["fill"], "#222222");
    assert_eq!(norm["keycap"]["overrides"]["segment"]["fill"], "#444444");
    assert_eq!(norm["keycap"]["overrides"]["retype"]["fill"], "#555555");
}
