//! The website contract (mew-site-80): what `mpl_prompt` offers, the checker
//! accepts and `site::verify` runs are one set. G-20 guard cases for the
//! live-VM drawing rule, the `LIVE_PROGRESS` payload and the requested-host rule.

use meowpuut_script::check::sig::enums::PHRASES;
use meowpuut_script::check::sig::host::{Act, HostFn, Ns, HOST_FNS};
use meowpuut_script::check::sig::{Arg, Ty};
use meowpuut_script::host::{Exec, HostId};
use meowpuut_script::outfit::tables::{Cat, Measures};
use meowpuut_script::site::{verify, Artifact, Policies};
use meowpuut_script::{mpl_prompt, Code, Report};

/// Stand-in measurements, cm; the real ones come from the cats' body packs.
const BODIES: [Measures; 2] = [
    Measures { cat: Cat::Mimimo, cm: [22.0, 36.0, 32.0, 42.0, 11.0, 13.0, 18.0, 22.0, 9.0, 8.0, 27.0, 4.5] },
    Measures { cat: Cat::Momo, cm: [18.37, 30.06, 26.72, 35.07, 9.185, 10.855, 15.03, 18.37, 7.515, 6.68, 22.545, 3.7575] },
];

fn run(source: &str, host: HostId) -> Result<Artifact, Box<Report>> {
    let mut contrast = |_: &_, _: &_| Ok(());
    verify(source, host, Policies { literal: &|_| None, contrast: &mut contrast, bodies: &BODIES }).map(|o| o.value.artifact)
}

fn codes(report: &Report) -> Vec<Code> {
    report.diagnostics.iter().map(|d| d.code).collect()
}

#[test]
fn every_prompt_example_passes_the_site_verifier() {
    for host in HostId::ALL {
        let artifact = run(mpl_prompt::example(host), host)
            .unwrap_or_else(|r| panic!("{} example: {:?}", host.id(), r.diagnostics));
        let kind_ok = match host.profile().exec {
            Exec::BakeTheme => matches!(artifact, Artifact::Theme { .. }),
            Exec::BakeViews => matches!(&artifact, Artifact::Views(v) if !v.is_empty()),
            Exec::Live => matches!(artifact, Artifact::Program { mbc_bytes } if mbc_bytes > 0),
            Exec::DataOnly => artifact == Artifact::Data,
            Exec::Outfit => matches!(artifact, Artifact::Outfit { mof1_bytes } if mof1_bytes > 0),
            Exec::Pattern => matches!(artifact, Artifact::Pattern { cats, panels } if cats > 0 && panels > 0),
        };
        assert!(kind_ok, "{}: {artifact:?}", host.id());
        let prompt = mpl_prompt::render(host);
        assert!(prompt.contains(&format!("`@meow 8.0 for {}`", host.id())), "{}", host.id());
        assert!(!prompt.contains("{{"), "{}: an unfilled slot", host.id());
    }
}

/// A source literal of `ty` that the checker accepts as an argument.
fn literal(ty: Ty) -> String {
    match ty {
        Ty::Num => "1".into(),
        Ty::Bool => "true".into(),
        Ty::Color => "#FFFFFF".into(),
        Ty::Text => format!("L.{}", PHRASES[0]),
        Ty::Str | Ty::TimerTag => "\"a\"".into(),
        // `asset.image` binds only as a top-level `let`; see `canvas_calling`.
        Ty::Image => "photo".into(),
        Ty::Vec2 => "vec2(1, 1)".into(),
        Ty::Vec4 => "vec4(0, 0, 1, 1)".into(),
        Ty::Vec3 => "vec3(1, 1, 1)".into(),
        Ty::TextSpans => "[{from: 0, to: 1}]".into(),
        Ty::HapticPattern => "[{at: 0, kind: \"tap\", strength: 1, sharp: 0.5, dur: 0}]".into(),
        Ty::Enum(members) => format!("\"{}\"", members[0]),
        Ty::Points => "[vec2(0, 0), vec2(8, 0), vec2(0, 8)]".into(),
        Ty::Rect => "{x: 0, y: 0, w: 4, h: 4}".into(),
        // A pool is a `state` field; see `canvas_calling`.
        Ty::Pool => "state.sparks".into(),
        Ty::ParticleShape => "\"circle\"".into(),
        Ty::Unit => panic!("no argument has type unit"),
    }
}

/// A keyboard.canvas program whose one view calls `h` with every required argument.
fn canvas_calling(h: &HostFn) -> String {
    let args: Vec<String> = h
        .args
        .iter()
        .filter_map(|a| match a {
            Arg::Val(_, ty) => Some(literal(*ty)),
            Arg::Opts(_) => None,
            Arg::RefSprite(_) => Some("blob".into()),
            Arg::RefFn(_) => Some("glow".into()),
            Arg::ConstSynth(_) => Some("{wave: \"sine\", freq: 440}".into()),
            Arg::RefEdge(_) => panic!("`{}` is not offered on keyboard.canvas", h.display()),
        })
        .collect();
    let call = format!("{}({})", h.display(), args.join(", "));
    let body = match h.name {
        "push" | "pop" => "  draw.push()\n  draw.pop()\n".to_string(),
        // `draw.path` takes its verbs in a trailing block.
        "path" => format!("  {call} {{\n    path.move(0, 0)\n    path.line(8, 0)\n  }}\n"),
        _ if h.act == Act::Pure && matches!(h.ret, Ty::Vec2 | Ty::Vec3 | Ty::Vec4) => format!("  draw.number({call}.x, 0, 0)\n"),
        _ if h.act == Act::Pure => format!("  draw.number({call}, 0, 0)\n"),
        _ => format!("  draw.push()\n  {call}\n  draw.pop()\n"),
    };
    let photo = if h.args.iter().any(|a| matches!(a, Arg::Val(_, Ty::Image))) {
        format!("let photo = asset.image(\"img:{}\")\n\n", "0".repeat(64))
    } else {
        String::new()
    };
    let pool = if h.args.iter().any(|a| matches!(a, Arg::Val(_, Ty::Pool))) {
        "state { sparks: list<Particle, 8> = [] }\n\n"
    } else {
        ""
    };
    format!(
        "@meow 8.0 for keyboard.canvas\n\nsprite blob 2x2 [kit.accent] {{\n  11\n  11\n}}\n\n\
         fn glow(uv: vec2) -> vec4 {{ return vec4(uv, 0.0, 1.0) }}\n\n{photo}{pool}view {{\n{body}}}\n"
    )
}

#[test]
fn live_drawing_is_exactly_what_the_vm_compiles() {
    let canvas = HostId::KeyboardCanvas.profile();
    let offered: Vec<&HostFn> = mpl_prompt::host_fns(canvas).collect();
    let prompt = mpl_prompt::render(HostId::KeyboardCanvas);
    for h in HOST_FNS.iter().filter(|h| h.ns == Ns::Draw) {
        let source = canvas_calling(h);
        let result = run(&source, HostId::KeyboardCanvas);
        if offered.iter().any(|o| o.ns == h.ns && o.name == h.name) {
            assert!(prompt.contains(&format!("{}(", h.display())), "{} offered but not in the prompt", h.display());
            if let Err(r) = result {
                panic!("{} is offered on keyboard.canvas but fails:\n{source}\n{:?}", h.display(), r.diagnostics);
            }
        } else {
            let r = result.expect_err(&format!("{} is not offered but passes", h.display()));
            assert!(codes(&r).contains(&Code::ECap001), "{}: {:?}", h.display(), r.diagnostics);
        }
    }
}

#[test]
fn a_draw_call_without_a_vm_opcode_fails_the_live_verifier() {
    let bezier = HOST_FNS.iter().find(|h| h.ns == Ns::Draw && h.name == "bezier").expect("draw.bezier");
    let r = run(&canvas_calling(bezier), HostId::KeyboardCanvas).expect_err("bezier has no MBC1 opcode");
    assert_eq!(codes(&r), vec![Code::ECap001]);
    assert!(r.checked.is_some(), "the checker allows it (the view evaluator draws it); MBC1 does not");
}

#[test]
fn the_header_must_name_the_requested_host() {
    let r = run(mpl_prompt::example(HostId::DecoWidget), HostId::KeyboardCanvas).expect_err("wrong host");
    assert!(codes(&r).contains(&Code::ETir001), "{:?}", r.diagnostics);
}

/// Brain ruling 2026-12-04: a not-drawn-yet code (`W-KDL-002`) is a notice
/// that passes the strict policy; any other warning fails it.
#[test]
fn strict_fails_on_warnings_but_not_on_not_drawn_yet_notices() {
    use meowpuut_script::site::strict_failures;
    // One param, so the contrast policy runs on its samples (`W-CON-001`).
    let src = meowpuut_script::studio::NEUTRAL_THEME
        .replacen("keyboard.theme\n", "keyboard.theme\nparams { a: num = 0.5 in 0..1 step 0.5 }\n", 1)
        + "\neffects {\n  scene: constellation\n}\n";
    let mut pass = |_: &_, _: &_| Ok(());
    let out = verify(&src, HostId::KeyboardTheme, Policies { literal: &|_| None, contrast: &mut pass, bodies: &BODIES }).expect("theme passes");
    assert_eq!(out.value.notices.iter().map(|d| d.code).collect::<Vec<_>>(), [Code::WKdl002]);
    assert!(strict_failures(&out).is_empty(), "{:?}", out.report.diagnostics);

    let mut fail = |_: &_, _: &_| Err("contrast 2.1:1".to_string());
    let out = verify(&src, HostId::KeyboardTheme, Policies { literal: &|_| None, contrast: &mut fail, bodies: &BODIES }).expect("warnings pass non-strict");
    assert_eq!(out.value.notices.len(), 1);
    assert!(strict_failures(&out).iter().any(|d| d.code == Code::WCon001), "{:?}", out.report.diagnostics);
}
