//! `Tests/pets-desk.json` (recorded from `design-preview/pc/pets/pets-core.js`
//! by `desk_vectors.mjs`, with the FINAL.md §4 edits it lists) replayed on
//! the Rust desk core, frame by frame.

#[path = "support/golden.rs"]
mod golden;

use golden::{parse, Json};
use meowpuut_pets::desk::{
    Desk, DeskEvent, Doors, Ground, GroundKind, Settings, Side, Size, TypingSeat, Walls, World, ART_BACK, ART_GROOM,
    ART_LOAF, ART_PEEK, ART_SIDE, ART_SLEEP, ART_WALK,
};
use meowpuut_pets::moments::{Clock, Mode};
use meowpuut_pets::pulse::{Candidates, Origin, Pulse};
use meowpuut_pets::Pet;

const VECTORS: &str = include_str!("../../../Tests/pets-desk.json");

fn int(j: &Json, k: &str) -> i64 {
    j.get(k).unwrap_or_else(|| panic!("missing {k} in {j:?}")).num()
}
fn f(j: &Json, k: &str) -> f64 {
    int(j, k) as f64
}
fn flag(j: &Json, k: &str) -> bool {
    match j.get(k) {
        Some(Json::Bool(b)) => *b,
        Some(Json::Num(n)) => *n != 0,
        other => panic!("flag {k}: {other:?}"),
    }
}
fn s<'a>(j: &'a Json, k: &str) -> &'a str {
    j.get(k).unwrap_or_else(|| panic!("missing {k}")).str()
}
fn cat(j: &Json) -> Pet {
    match s(j, "cat") {
        "mimi" => Pet::Mimimo,
        "momo" => Pet::Momo,
        c => panic!("cat {c}"),
    }
}
fn name(p: Pet) -> &'static str {
    match p {
        Pet::Mimimo => "mimi",
        Pet::Momo => "momo",
    }
}

fn world(j: &Json) -> World {
    let grounds = j
        .get("grounds")
        .unwrap()
        .arr()
        .iter()
        .map(|g| Ground {
            id: int(g, "id") as u32,
            kind: match s(g, "kind") {
                "floor" => GroundKind::Floor,
                "shelf" => GroundKind::Shelf,
                "edge" => GroundKind::Edge,
                "home" => GroundKind::Home,
                k => panic!("kind {k}"),
            },
            x0: f(g, "x0"),
            x1: f(g, "x1"),
            y: f(g, "y"),
            ox: f(g, "ox"),
            behind: flag(g, "behind"),
            peek_only: flag(g, "peekOnly"),
            owner: int(g, "owner") as u32,
        })
        .collect();
    let sides = j
        .get("sides")
        .unwrap()
        .arr()
        .iter()
        .map(|x| Side { dir: int(x, "dir") as i8, ground: int(x, "ground") as u32, stand_x: f(x, "stand_x") })
        .collect();
    let d = j.get("doors").unwrap();
    let w = j.get("walls").unwrap();
    World {
        grounds,
        sides,
        doors: Doors { out_x: f(d, "out_x"), out_y: f(d, "out_y"), out_vy: f(d, "out_vy"), home_x: f(d, "home_x") },
        walls: Walls { x0: f(w, "x0"), x1: f(w, "x1"), top: f(w, "top"), bottom: f(w, "bottom") },
    }
}

fn settings(j: &Json) -> Settings {
    let art = |a: &Json| {
        a.arr().iter().fold(0u8, |bits, n| {
            bits | match n.str() {
                "loaf" => ART_LOAF,
                "groom" => ART_GROOM,
                "sleep" => ART_SLEEP,
                "back" => ART_BACK,
                "walk" => ART_WALK,
                "peek" => ART_PEEK,
                "side" => ART_SIDE,
                x => panic!("art {x}"),
            }
        })
    };
    let arts = j.get("art").unwrap().arr();
    let sizes = j.get("size").unwrap().arr();
    let size = |k: usize| {
        let wh = sizes[k].arr();
        Size { w: wh[0].num() as f64, h: wh[1].num() as f64 }
    };
    Settings {
        mode: match s(j, "mode") {
            "full" => Mode::Full,
            "quiet" => Mode::Quiet,
            "off" => Mode::Off,
            m => panic!("mode {m}"),
        },
        reduce_motion: flag(j, "reduce"),
        typing: match s(j, "typing") {
            "split" => TypingSeat::Split,
            "glass" => TypingSeat::Glass,
            t => panic!("typing {t}"),
        },
        art: [art(&arts[0]), art(&arts[1])],
        size: [size(0), size(1)],
    }
}

fn row(t: i64, i: i64, d: &Desk, pet: Pet) -> String {
    let v = d.cat(pet);
    let r = |x: f64| (x * 100.0 + 0.5).floor() as i64;
    format!(
        "{t} {i} {} {} {} {} {} {} {} {} {} {} {}",
        v.body.name(),
        r(v.x),
        r(v.y),
        v.facing,
        v.pose.name(),
        v.face.name(),
        v.seat.name(),
        v.act.name(),
        v.react.map_or("", |k| k.name()),
        u8::from(v.asleep),
        r(v.sink)
    )
}

fn json_row(j: &Json) -> String {
    j.arr()
        .iter()
        .map(|x| match x {
            Json::Num(n) => n.to_string(),
            Json::Str(s) => s.clone(),
            other => panic!("{other:?}"),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn event(t: i64, e: DeskEvent) -> Option<String> {
    let (kind, who) = match e {
        DeskEvent::Petted(p) => ("pet", name(p)),
        DeskEvent::Found(p) => ("play", name(p)),
        DeskEvent::Duet => ("play", "both"),
        DeskEvent::DropAccepted { cat, .. } => ("drop", name(cat)),
        DeskEvent::Moment => ("moment", ""),
        DeskEvent::Step => ("step", ""),
        DeskEvent::Home(p) => ("home", name(p)),
        _ => return None,
    };
    Some(format!("{t} {kind} {who}"))
}

fn first_difference(name: &str, what: &str, got: &[String], want: &[String]) {
    if got == want {
        return;
    }
    let i = got.iter().zip(want).position(|(a, b)| a != b).unwrap_or(got.len().min(want.len()));
    let around = |v: &[String]| v[i.saturating_sub(3)..(i + 3).min(v.len())].join("\n    ");
    panic!(
        "{name}: {what} differ at #{i} (got {}, want {})\n  got:\n    {}\n  want:\n    {}",
        got.len(),
        want.len(),
        around(got),
        around(want)
    );
}

struct Replay {
    rows: Vec<String>,
    events: Vec<String>,
}

fn replay(case: &Json) -> Replay {
    let st = case.get("settings").unwrap();
    let (day, minute) = (int(st, "day") as u32, int(st, "minute") as u16);
    let clock = |t: i64| Clock { mono_ms: t as u64, day, minute };
    let worlds: Vec<World> = case.get("worlds").unwrap().arr().iter().map(world).collect();
    let steps = case.get("steps").unwrap().arr();
    let mut d = Desk::new(settings(st), int(st, "seed") as u32);
    d.set_world(clock(0), worlds[0].clone());
    let (mut rows, mut events) = (Vec::new(), Vec::new());
    let mut last = [String::new(), String::new()];
    let mut si = 0;
    let until = int(case, "until");
    for t in (0..=until).step_by(16) {
        d.update(clock(t));
        while si < steps.len() && int(&steps[si], "t") == t {
            let s = &steps[si];
            let c = clock(t);
            match self::s(s, "do") {
                "world" => d.set_world(c, worlds[int(s, "i") as usize].clone()),
                "place" => assert!(d.place(c, cat(s), int(s, "ground") as u32, f(s, "x"))),
                "stay" => d.stay(c, cat(s)),
                "out" => d.set_out(c, cat(s), flag(s, "on")),
                "pointer" => d.pointer(c, f(s, "x"), f(s, "y"), flag(s, "down")),
                "press" => d.press(c, cat(s), f(s, "x"), f(s, "y")),
                "drag" => d.drag(c, cat(s), f(s, "x"), f(s, "y")),
                "release" => d.release(c, cat(s)),
                "hidden" => d.set_hidden(c, flag(s, "on")),
                "force" => {
                    let act = match self::s(s, "act") {
                        "boop" => meowpuut_pets::desk::Act::Boop,
                        a => panic!("act {a}"),
                    };
                    assert!(d.force(c, cat(s), act));
                }
                "pulse" => {
                    let p = Pulse {
                        seq: int(s, "seq") as u32,
                        keys: int(s, "keys") as u32,
                        commits: int(s, "commits") as u32,
                        graphemes: int(s, "graphemes") as u32,
                        display: 0,
                        composing: flag(s, "composing"),
                        origin: flag(s, "has").then(|| Origin {
                            x: int(s, "ox") as i16,
                            y: int(s, "oy") as i16,
                            line: int(s, "line") as u8,
                        }),
                        candidates: Candidates { expanded: flag(s, "expanded"), above: flag(s, "above") },
                    };
                    // Through the wire format, as the pet process receives it.
                    let p = Pulse::from_bytes(&p.to_bytes()).unwrap();
                    d.pulse(c, &p, int(s, "owner") as u32);
                }
                other => panic!("step {other}"),
            }
            si += 1;
        }
        for (i, pet) in [Pet::Mimimo, Pet::Momo].into_iter().enumerate() {
            let r = row(t, i as i64, &d, pet);
            let key = r.split_once(' ').map(|x| x.1.to_string()).unwrap_or_default();
            if key != last[i] {
                last[i] = key;
                rows.push(r);
            }
        }
        events.extend(d.take_events().into_iter().filter_map(|e| event(t, e)));
    }
    assert_eq!(si, steps.len(), "every step ran");
    Replay { rows, events }
}

#[test]
fn golden_desk() {
    let root = parse(VECTORS);
    assert_eq!(root.get("format").map(Json::str), Some("meowpuut-pets-desk-1"));
    let cases = root.get("cases").unwrap().arr();
    let mut rows = 0;
    let mut adjusted = 0;
    for case in cases {
        let name = s(case, "name");
        let got = replay(case);
        let want: Vec<String> = case.get("changes").unwrap().arr().iter().map(json_row).collect();
        let want_events: Vec<String> = case.get("events").unwrap().arr().iter().map(json_row).collect();
        let got_events: Vec<String> = got.events.iter().map(|e| e.trim_end().to_string()).collect();
        let want_events: Vec<String> = want_events.iter().map(|e| e.trim_end().to_string()).collect();
        first_difference(name, "changes", &got.rows, &want);
        first_difference(name, "events", &got_events, &want_events);
        rows += want.len();
        if s(case, "source") == "adjusted" {
            adjusted += 1;
            assert!(!case.get("adjustments").unwrap().arr().is_empty(), "{name}: adjusted without a reason");
        }
    }
    assert!(cases.len() >= 9 && rows >= 300, "{} cases, {rows} rows", cases.len());
    assert!(adjusted >= 2);
}

/// The replay does not depend on the shell's frame rate where the prototype
/// did not either: a cat that only sits is identical at 16 ms and 50 ms steps.
#[test]
fn sitting_cats_do_not_care_about_the_frame_rate() {
    let root = parse(VECTORS);
    let case = root.get("cases").unwrap().arr().iter().find(|c| s(c, "name") == "sleep").unwrap();
    let st = case.get("settings").unwrap();
    let w = world(&case.get("worlds").unwrap().arr()[0]);
    let run = |step: usize| {
        let clock = |t: u64| Clock { mono_ms: t, day: 20_416, minute: 942 };
        let mut d = Desk::new(settings(st), 1);
        d.set_world(clock(0), w.clone());
        d.pointer(clock(0), 600.0, 500.0, false);
        d.place(clock(0), Pet::Mimimo, 1, 984.0);
        d.stay(clock(0), Pet::Mimimo);
        let mut asleep_at = None;
        for t in (0..=130_000).step_by(step) {
            d.update(clock(t as u64));
            if asleep_at.is_none() && d.cat(Pet::Mimimo).asleep {
                asleep_at = Some(t);
            }
        }
        asleep_at.unwrap()
    };
    assert!(run(16) > 120_000 && run(16) <= 120_016);
    assert!(run(50) > 120_000 && run(50) <= 120_050);
}
