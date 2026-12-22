//! Wall-clock of the compile (its flash gate included) for the built-in skins and for a few malicious themes:
//! `cargo run --release -p meowpuut-kdl --example flash_compile_times`.
use meowpuut_kdl::builder::{compile_builtin_thm, compile_thm, ThmCompileOptions};
use meowpuut_script::fold::ParamOverrides;

const HEAD: &str = "@meow 8.0 for keyboard.theme\n\npalette light {\n  deck: #EFE6DE -> #E3D9D0 @ 180deg\n  bar: #F4EEE8 ink #2B2520 / #7A7068\n  pill: #3E6B68 -> #2E5250 text #FFFFFF\n  keys: #F6F1EC util #E4DCD4 text #2B2520 border #CFC5BB accent #3E6B68\n}\n\npalette dark {\n  deck: #26221F -> #1D1A18 @ 180deg\n  bar: #2F2A26 ink #F4EEE8 / #A89E95\n  pill: #6E9C98 -> #4F7C78 text #FFFFFF\n  keys: #3A342F util #2F2A26 text #F4EEE8 border #4A433D accent #6E9C98\n}\n\n";

fn main() {
    for skin in ["current", "classic", "pixel", "glyph", "centenary"] {
        let t = std::time::Instant::now();
        let r = compile_builtin_thm(skin, 0);
        println!("built-in {skin}: {:?} {}", t.elapsed(), r.map(|c| format!("{} bytes", c.bytes.len())).unwrap_or_else(|e| format!("{e:?}")));
    }
    let cases: Vec<(&str, String)> = vec![
        ("return burst + energyBar", "effects {\n  triggers: return burst space energyBar\n}\n".into()),
        ("heatmap keyLight", "effects {\n  keyLight: heatmap #FF6633 / #FF8855 1.2x 600ms\n}\n".into()),
        ("six scenes: waterPond", "effects {\n  scene: waterPond 1.0x react 1.0x #5B8A86 / #7DB3AE\n}\n".into()),
        ("clock-driven field view", "view backdrop {\n  draw.field(\"sea\", 0, 0, box.w, 120, {cell: 6, passes: 1})\n}\n".into()),
        ("shader strobe (refused)", "fn strobe(uv: vec2, time: num) -> vec4 {\n  let s = step(0.0, sin(time * 40.0))\n  return vec4(s, s, s, 1.0)\n}\ndeckShader { use strobe }\n".into()),
        ("heavy 1x48-loop shader", "fn heavy(uv: vec2, time: num) -> vec4 {\n  var v = 0.0\n  for i in 0..48 {\n    v += sin(uv.x * i + time * 0.1) * cos(uv.y * i - time * 0.1) * 0.001\n  }\n  return vec4(0.5 + v, 0.5, 0.5, 0.05)\n}\ndeckShader { use heavy }\n".into()),
        ("return flash (refused)", "effects {\n  triggers: return flash\n}\n".into()),
    ];
    for (name, extra) in cases {
        let src = format!("{HEAD}{extra}");
        let t = std::time::Instant::now();
        let r = compile_thm(&src, &ParamOverrides::default(), ThmCompileOptions::default());
        println!("{name}: {:?} {}", t.elapsed(), match r { Ok(c) => format!("ok {} bytes", c.bytes.len()), Err(e) => format!("{e:?}").chars().take(110).collect::<String>() });
    }
}
