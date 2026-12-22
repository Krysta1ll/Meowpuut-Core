//! The 8.0 `HOST` ABI is frozen: every shipped `(cap, fn_id)` keeps its name and arity,
//! whatever is added later (`host_abi::LATE`). Shipped modules name calls only by id.

use meowpuut_script::host::Cap;
use meowpuut_script::mbc::host_abi::{entries_for_cap, HostTarget};

fn describe(cap: Cap) -> Vec<String> {
    entries_for_cap(cap)
        .into_iter()
        .map(|e| {
            let name = match e.target {
                HostTarget::Fn(h) => h.display(),
                HostTarget::Snap(s) => format!("{}.{}", s.ns.name(), s.name),
                HostTarget::Kit { token, .. } => format!("kit.{}", token.name),
                HostTarget::Phrase { name, .. } => format!("L.{name}"),
            };
            format!("{:?} {} {} {} {}", cap, e.fn_id, name, e.args, e.rets)
        })
        .collect()
}

#[test]
fn the_8_0_host_tables_never_change() {
    let golden = include_str!("golden/host_abi_8_0.txt");
    let now: Vec<String> = Cap::ALL.into_iter().flat_map(describe).collect();
    for line in golden.lines().filter(|l| !l.is_empty()) {
        assert!(now.iter().any(|n| n == line), "8.0 HOST entry moved or changed: {line}");
    }
}

#[test]
#[ignore = "prints the current tables; used once to write golden/host_abi_8_0.txt"]
fn print_tables() {
    for cap in Cap::ALL {
        for line in describe(cap) {
            println!("{line}");
        }
    }
}

#[test]
fn no_two_host_entries_of_a_capability_share_an_id() {
    for cap in Cap::ALL {
        let mut ids: Vec<u16> = entries_for_cap(cap).into_iter().map(|e| e.fn_id).collect();
        ids.sort_unstable();
        let shared = ids.windows(2).find(|w| w[0] == w[1]);
        assert_eq!(shared, None, "{cap:?}: a new entry took a reserved id (`draw.textMetrics` sits at 3)");
    }
}
