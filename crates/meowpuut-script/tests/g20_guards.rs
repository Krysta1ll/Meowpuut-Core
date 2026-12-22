//! G-20: the hard-invariant and grant-matrix guards (LANGUAGE.md §8.6 #12,
//! HOSTS.md §2.7). Each one fails when a table change would break an
//! invariant, so a new capability row cannot slip past them.

use meowpuut_script::check::sig::host::{Ns, HOST_FNS, SNAPSHOTS};
use meowpuut_script::check::sig::stdlib::STD_FNS;
use meowpuut_script::host::table::{grant_matrix_holds, TYPING_FORBIDDEN};
use meowpuut_script::host::{Cap, HostId, Tier, PROFILES};

/// The names LANGUAGE.md §8.1 bars from a host with typing-derived signals.
const TYPING_FORBIDDEN_NAMES: [&str; 8] = ["save", "pads", "touch", "sfx", "haptic", "motion", "particles", "time"];

/// Names that would be network, IPC, file or clipboard access (invariant 3).
const IO_WORDS: [&str; 18] = [
    "net", "network", "http", "https", "fetch", "socket", "ipc", "file", "files", "fs", "clipboard", "paste", "copy",
    "url", "open", "download", "upload", "share",
];

fn is_io(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    IO_WORDS.contains(&lower.as_str()) || ["http", "socket", "clipboard", "download", "upload"].iter().any(|w| lower.contains(w))
}

#[test]
fn typing_signal_hosts_grant_none_of_the_forbidden_caps_and_stop_at_t1() {
    let typing: Vec<_> = PROFILES.iter().filter(|p| p.typing_signals).collect();
    assert!(typing.iter().any(|p| p.id == "keyboard.theme"));
    for p in typing {
        for cap in p.caps.iter() {
            assert!(!TYPING_FORBIDDEN_NAMES.contains(&cap.name()), "{} grants `{}`", p.id, cap.name());
        }
        assert!(p.max_tier <= Tier::T1, "{} reaches {}", p.id, p.max_tier.name());
    }
    assert!(grant_matrix_holds(&PROFILES));
}

#[test]
fn every_existing_cap_named_forbidden_is_in_the_guard_set() {
    // A new `Cap::Motion` or `Cap::Particles` that is not added to
    // `TYPING_FORBIDDEN` fails here.
    for cap in Cap::ALL {
        assert_eq!(TYPING_FORBIDDEN.contains(cap), TYPING_FORBIDDEN_NAMES.contains(&cap.name()), "{}", cap.name());
    }
}

#[test]
fn adding_a_forbidden_grant_or_a_higher_tier_to_keyboard_theme_fails_the_guard() {
    let theme = HostId::KeyboardTheme.profile();
    assert!(theme.typing_signals);
    for cap in TYPING_FORBIDDEN.iter() {
        let mut broken = *theme;
        broken.caps = broken.caps.with(cap);
        assert!(!grant_matrix_holds(&[broken]), "adding `{}` is not caught", cap.name());
    }
    let mut broken = *theme;
    broken.max_tier = Tier::T2;
    assert!(!grant_matrix_holds(&[broken]));
    // Hosts without typing signals may hold the same grants.
    let mut canvas = *HostId::KeyboardCanvas.profile();
    canvas.caps = canvas.caps.union(TYPING_FORBIDDEN);
    assert!(!canvas.typing_signals && grant_matrix_holds(&[canvas]));
}

#[test]
fn no_table_exposes_network_file_ipc_or_clipboard_access() {
    let mut names: Vec<String> = Vec::new();
    names.extend(Cap::ALL.iter().map(|c| c.name().to_string()));
    names.extend(Ns::ALL.iter().map(|n| n.name().to_string()));
    names.extend(HOST_FNS.iter().map(|f| f.name.to_string()));
    names.extend(SNAPSHOTS.iter().map(|s| s.name.to_string()));
    names.extend(STD_FNS.iter().map(|f| f.name.to_string()));
    for p in PROFILES.iter() {
        names.extend(p.events.iter().map(|e| e.name.to_string()));
        names.extend(p.cart_keys.iter().map(|k| k.name.to_string()));
    }
    assert!(names.len() > 100);
    let io: Vec<_> = names.iter().filter(|n| is_io(n)).collect();
    assert!(io.is_empty(), "I/O names: {io:?}");
}

#[test]
fn vm_opcode_table_has_no_io_and_timer_is_barred_from_typing_hosts() {
    use meowpuut_script::mbc::format::{
        abc, abx, Block, Entry, EntryKind, Func, Module, Op, TimerOp, COST_TABLE, LANG,
    };
    use meowpuut_script::mbc::{encode, verify, Policy};

    let op_names: Vec<String> = Op::ALL.iter().map(|o| format!("{o:?}")).collect();
    assert!(op_names.iter().any(|n| n == "JmpBack"));
    assert!(op_names.iter().any(|n| n == "Timer"));
    let io: Vec<_> = op_names.iter().filter(|n| is_io(n)).collect();
    assert!(io.is_empty(), "VM I/O opcodes: {io:?}");

    // Every typing_signals host refuses Op::Timer and EntryKind::Timer at verify time.
    for (host_idx, host) in HostId::ALL.iter().enumerate() {
        let profile = host.profile();
        if !profile.typing_signals {
            continue;
        }
        let policy = Policy { host: *host, granted: profile.caps };
        let timer_op_mod = Module {
            lang: LANG,
            cost: COST_TABLE,
            host: host_idx as u16,
            caps: 0,
            state_slots: 0,
            save_slots: 0,
            save_meta: None,
            max_stack: 1,
            max_depth: 1,
            consts: vec![],
            funcs: vec![Func { start: 0, len: 2, regs: 1, params: 0, rets: 0 }],
            entries: vec![Entry { kind: EntryKind::View, view: 0, func: 0 }],
            code: vec![
                abc(Op::Timer, 0, TimerOp::Active as u8, 0),
                abc(Op::Ret, 0, 0, 0),
            ],
            blocks: vec![Block { start: 0, fuel: 3 }],
            ext: meowpuut_script::mbc::ExtTable::default(),
        };
        assert_eq!(verify(&encode(&timer_op_mod), &policy).unwrap_err().code(), "E-MBC-024");

        let timer_entry_mod = Module {
            lang: LANG,
            cost: COST_TABLE,
            host: host_idx as u16,
            caps: 0,
            state_slots: 0,
            save_slots: 0,
            save_meta: None,
            max_stack: 2,
            max_depth: 1,
            consts: vec![],
            funcs: vec![Func { start: 0, len: 1, regs: 2, params: 2, rets: 0 }],
            entries: vec![Entry { kind: EntryKind::Timer, view: 0, func: 0 }],
            code: vec![abx(Op::Ret, 0, 0)],
            blocks: vec![Block { start: 0, fuel: 1 }],
            ext: meowpuut_script::mbc::ExtTable::default(),
        };
        assert_eq!(verify(&encode(&timer_entry_mod), &policy).unwrap_err().code(), "E-MBC-010");
    }
}

#[test]
fn the_playground_feeds_panel_data_only_by_simulation_and_never_widens_a_host() {
    use meowpuut_script::host::table::{simulate, PANEL_DATA};
    // HOSTS.md §2.1: `text`, `battery`, `session` are 「模擬」 in the playground column.
    let native = HostId::WebPlayground.profile();
    assert!(!native.typing_signals && native.max_tier == Tier::T2);
    for cap in [Cap::Text, Cap::Battery, Cap::Session] {
        assert!(!native.caps.contains(cap), "native web.playground grants `{}`", cap.name());
    }
    for host in HostId::ALL {
        let sim = simulate(host);
        assert!(std::ptr::eq(sim.profile, host.profile()), "{} is simulated with another row", host.id());
        assert!(sim.panel.is_subset_of(PANEL_DATA.intersect(host.profile().caps)), "{}", host.id());
    }
    assert!(simulate(HostId::DecoIsland).panel.contains(Cap::Session));
    assert!(!simulate(HostId::DecoWidget).profile.caps.contains(Cap::Pads));
    let reads_battery = "@meow 8.0 for web.playground\n\nview {\n  draw.clear(kit.deck)\n  draw.number(battery.level, 10, 10, {size: 12, color: kit.ink})\n}\n";
    let report = meowpuut_script::check(reads_battery, None);
    assert!(report.diagnostics.iter().any(|d| d.code == meowpuut_script::Code::ECap001), "{:?}", report.diagnostics);
}
