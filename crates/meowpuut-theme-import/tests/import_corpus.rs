use std::{collections::BTreeMap, fs, path::Path};

use meowpuut_theme_import::{import_theme, ImportResult, INPUT_LIMIT};

const CASES: &str = include_str!("../../../Tests/import_corpus/cases.tsv");

#[test]
fn import_corpus() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut totals = BTreeMap::<&str, (usize, usize)>::new();
    let mut failures = Vec::new();
    for scenario in CASES.lines().filter(|line| !line.starts_with('#')) {
        let mut fields = scenario.split('\t');
        let group = fields.next().unwrap();
        let path = fields.next().unwrap();
        let ok = fields.next().unwrap() == "ok";
        let diagnostic = fields.next();
        let version = fields.next();
        let result = import_theme(&fs::read(root.join(path)).unwrap(), &[]);
        if !matches_case(&result, ok, diagnostic) || version.is_some_and(|v| result.version.as_deref() != Some(v)) {
            failures.push(format!(
                "{path} wanted ok={ok}, {diagnostic:?}, {version:?}; got ok={}, {:?} and {:?}",
                result.ok, result.version, result.diagnostics
            ));
        }
        let total = totals.entry(group).or_default();
        if ok { total.0 += 1 } else { total.1 += 1 }
    }
    for (group, (passed, expected_errors)) in totals {
        println!("{group}\t{passed}\t{expected_errors}");
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn matches_case(result: &ImportResult, ok: bool, diagnostic: Option<&str>) -> bool {
    result.ok == ok && result.theme_json.is_some() == ok
        && diagnostic.is_none_or(|code| result.diagnostics.iter().any(|d| d.code == code))
}

#[test]
fn source_limits_and_diagnostic_ranges() {
    let short = b"@meow 8.0\npalette light {\n  deck: #fff\n}\n//";
    let mut long = short.to_vec();
    long.resize(INPUT_LIMIT, b' ');
    assert!(import_theme(&long, &[]).ok);
    long.push(b' ');
    assert!(matches_case(&import_theme(&long, &[]), false, Some("E-LIM-001")));

    let mut legacy = b"@meow 6.0\npalette { deck: #fff }\n//".to_vec();
    legacy.resize(meowpuut_skin::limits::MANIFEST, b' ');
    assert!(import_theme(&legacy, &[]).ok);

    let mut program = b"@meow 8.0\nlet n = 1\npalette { deck: #fff }\n//".to_vec();
    program.resize(meowpuut_script::limits::SOURCE_BYTES_PROGRAM + 1, b' ');
    // Include the padding in the extracted source, which trims trailing blanks.
    program.push(b'.');
    assert!(matches_case(&import_theme(&program, &[]), false, Some("E-LIM-001")));

    let quoted = include_bytes!("../../../Tests/import_corpus/paste/fullwidth-quote.mew");
    for source in [quoted.to_vec(), String::from_utf8_lossy(quoted).replace('\n', "\r\n").into_bytes()] {
        let doc = import_theme(&source, &[]);
        let d = doc.diagnostics.iter().find(|d| d.code == "E-LEX-001").unwrap();
        assert_eq!((d.line, d.col_utf16, d.end_line, d.end_col_utf16), (5, 25, 5, 26));
        assert!(d.help.as_deref().unwrap().contains("＂"));
    }

    let multi = concat!(
        "Draft:\n```\n@meow 8.0\npalette { deck: #fff }\n```\n\n",
        "Final:\n```\n@meow 8.0\nparams { mode: \"🌙\" | ＂cold＂ = \"cold\" }\npalette { deck: #fff }\n```\n",
    );
    for source in [multi.as_bytes().to_vec(), multi.replace('\n', "\r\n").into_bytes()] {
        let doc = import_theme(&source, &[]);
        assert!(matches_case(&doc, false, Some("W-IMP-001")));
        let d = doc.diagnostics.iter().find(|d| d.code == "E-LEX-001").unwrap();
        assert_eq!((d.line, d.col_utf16, d.end_line, d.end_col_utf16), (10, 23, 10, 24));
    }
}

fn make_mpt3(src: &str) -> String {
    let digest = meowpuut_skin::codec::sha256(src.as_bytes());
    let mut framed = Vec::with_capacity(4 + src.len());
    framed.extend_from_slice(&digest[..4]);
    framed.extend_from_slice(src.as_bytes());
    format!("MPT3-{}", meowpuut_skin::codec::b64url_encode(&framed))
}

#[test]
fn share_code_precedence_and_errors() {
    let mpt3 = make_mpt3("@meow 8.0\npalette light {\n  deck: #F0F0F0\n}\n");
    let wrapped_mpt3 = format!(
        "Share:\n{mpt3}\n\n```meow\n@meow 6.0\npalette light {{ deck: #FFFFFF }}\n```\n"
    );
    let doc = import_theme(wrapped_mpt3.as_bytes(), &[]);
    assert!(doc.ok);
    assert_eq!(doc.version.as_deref(), Some("8.0"));
    assert!(doc.theme_json.is_some());

    let broken_mpt3 = "Prefix MPT3-AAAA!\n\n```meow\n@meow 6.0\npalette light { deck: #FFFFFF }\n```\n";
    assert!(matches_case(&import_theme(broken_mpt3.as_bytes(), &[]), false, Some("E-PKG-001")));

    let oversized_mpt3 = format!("MPT3-{}", "A".repeat(180 * 1024 + 1));
    assert!(matches_case(&import_theme(oversized_mpt3.as_bytes(), &[]), false, Some("E-PKG-002")));

    let mpt2 = meowpuut_skin::ugc_package::encode_share_code(
        doc.theme_json.as_deref().unwrap().as_bytes(),
    )
    .unwrap();
    let wrapped_mpt2 = format!("Copy: ({mpt2}) thanks!\n\n```meow\n@meow 6.0\nbroken\n```\n");
    let doc2 = import_theme(wrapped_mpt2.as_bytes(), &[]);
    assert!(doc2.ok, "{:?}", doc2.diagnostics);
    assert!(doc2.theme_json.is_some());
    assert!(matches_case(&import_theme(b"MPT2-AAAA", &[]), false, Some("E-PKG-001")));
}

#[test]
fn legacy_json_path_refuses_signed_skin_manifests() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Tests/import_corpus/studio");
    // Refused before install, so the themes folder is never touched.
    let themes = root.join("never-created");
    for entry in fs::read_dir(&root).unwrap() {
        let json = fs::read_to_string(entry.unwrap().path()).unwrap();
        for text in [json.clone(), format!("Here it is:\n```json\n{json}\n```\n")] {
            let error = meowpuut_skin::ugc_package::import_ai_text_capped(&text, &themes, usize::MAX).unwrap_err();
            assert_eq!(error.code, meowpuut_skin::Code::Kind, "{}", error.detail);
            assert!(matches_case(&import_theme(text.as_bytes(), &[]), false, Some("E-IMP-002")));
        }
    }
    assert!(!themes.exists());
}

#[test]
fn an_imported_theme_cannot_learn_how_many_words_were_chosen() {
    let of = |kinds: &str, what: &str, pass: &str| {
        let source = format!(
            "@meow 8.0 for keyboard.theme\npalette light {{\n  deck: #F0E9DA -> #F0E9DA @ 180deg\n}}\n\
             fn piece(what: {kinds}) {{\n  draw.push()\n  draw.follow({what}, {{shift: vec2(0, -2)}})\n  draw.rrect(0, 0, 9, 4, 1, #2450B5)\n  draw.pop()\n}}\n\
             view keycap {{\n  piece({pass})\n}}\n"
        );
        import_theme(source.as_bytes(), &[])
    };
    let fine = of("\"press\" | \"tap\"", "what", "\"press\"");
    assert!(!fine.diagnostics.iter().any(|d| d.code == "E-SAF-001"), "{:?}", fine.diagnostics);
    for (kinds, what, pass) in [("\"press\" | \"tap\"", "\"picks\"", "\"press\""), ("\"press\" | \"picks\"", "what", "\"picks\"")] {
        let got = of(kinds, what, pass);
        assert!(matches_case(&got, false, Some("E-SAF-001")), "{what}: {:?}", got.diagnostics);
    }
}
