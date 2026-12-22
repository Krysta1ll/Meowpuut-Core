//! `MBC1` verifier contract (LANGUAGE.md §16.3, ROADMAP §6.2 `fuzz_verify`):
//! untrusted bytes never panic and verify in linear time; hand-built modules
//! are accepted or rejected with the expected `E-MBC` code.

use meowpuut_script::host::{Cap, CapSet, HostId};
use meowpuut_script::mbc::format::{
    abc, abx, ext, Block, Const, Entry, EntryKind, Func, Module, Op, TimerOp, COST_TABLE, LANG, MAX_BYTES,
};
use meowpuut_script::mbc::verify::MIN_BACK_EDGE_FUEL;
use meowpuut_script::mbc::{decode, encode, verify, ExtTable, MbcError, Policy};
use std::time::{Duration, Instant};

const GRANTED: CapSet = CapSet::of(&[Cap::Draw, Cap::Pads, Cap::Touch, Cap::Save, Cap::Rand]);

fn policy() -> Policy {
    Policy { host: HostId::KeyboardCanvas, granted: GRANTED }
}

fn host_index(host: HostId) -> u16 {
    HostId::ALL.iter().position(|h| *h == host).unwrap() as u16
}

/// tick: a counted loop adding 1 to state[0] three times; view: CLEAR;
/// press: `rand` then a helper call, result to state[0]; helper: doubles.
fn valid() -> Module {
    let code = vec![
        // f0 tick (block 0 @0, block 1 @3, block 2 @5)
        abx(Op::LoadI, 0, 3),
        abx(Op::GetG, 1, 0),
        abx(Op::LoadK, 2, 0),
        abc(Op::Add, 1, 1, 2),
        abx(Op::Loop, 0, 3),
        abx(Op::SetG, 1, 0),
        abc(Op::Ret, 0, 0, 0),
        // f1 view @7
        abx(Op::LoadI, 0, 1),
        abc(Op::Mov, 1, 0, 0),
        abc(Op::Mov, 2, 0, 0),
        abc(Op::Mov, 3, 0, 0),
        abc(Op::Draw, 0, 0x01, 0),
        abc(Op::Ret, 0, 0, 0),
        // f2 press @13
        abc(Op::Host, 0, Cap::Rand as u8, 0),
        ext(0, 1),
        abc(Op::Call, 0, 3, 0),
        abx(Op::SetG, 0, 0),
        abc(Op::Ret, 0, 0, 0),
        // f3 helper @18
        abc(Op::Add, 0, 0, 0),
        abc(Op::Ret, 0, 1, 0),
    ];
    Module {
        lang: LANG,
        cost: COST_TABLE,
        host: host_index(HostId::KeyboardCanvas),
        caps: 0,
        state_slots: 1,
        save_slots: 0,
        max_stack: 9,
        max_depth: 2,
        consts: vec![Const::Num(1.0), Const::Str("喵".into())],
        funcs: vec![
            Func { start: 0, len: 7, regs: 3, params: 0, rets: 0 },
            Func { start: 7, len: 6, regs: 4, params: 0, rets: 0 },
            Func { start: 13, len: 5, regs: 8, params: 7, rets: 0 },
            Func { start: 18, len: 2, regs: 1, params: 1, rets: 1 },
        ],
        entries: vec![
            Entry { kind: EntryKind::Tick, view: 0, func: 0 },
            Entry { kind: EntryKind::View, view: 0, func: 1 },
            Entry { kind: EntryKind::Press, view: 0, func: 2 },
        ],
        code,
        blocks: vec![
            Block { start: 0, fuel: 3 },
            Block { start: 3, fuel: 2 },
            Block { start: 5, fuel: 2 },
            Block { start: 7, fuel: 9 },
            Block { start: 13, fuel: 10 },
            Block { start: 18, fuel: 2 },
        ],
        ext: ExtTable::default(),
        save_meta: None,
    }
}

fn code_of(m: &Module, p: &Policy) -> Result<(), &'static str> {
    verify(&encode(m), p).map(|_| ()).map_err(MbcError::code)
}

#[test]
fn valid_module_round_trips_and_verifies() {
    let m = valid();
    let bytes = encode(&m);
    assert_eq!(decode(&bytes).unwrap(), m);
    assert_eq!(verify(&bytes, &policy()).unwrap().module(), &m);
}

#[test]
fn invalid_modules_are_rejected_with_their_code() {
    let p = policy();
    let case = |edit: &dyn Fn(&mut Module), want: &str| {
        let mut m = valid();
        edit(&mut m);
        assert_eq!(code_of(&m, &p), Err(want), "{want}");
    };
    case(&|m| m.code[0] = 0xFF, "E-MBC-011");
    // A backward edge that is not a counted LOOP.
    case(&|m| m.code[4] = abx(Op::Jmp, 0, 3), "E-MBC-017");
    // A block (so a possible jump target) inside the extension word of HOST.
    case(&|m| m.blocks.insert(5, Block { start: 14, fuel: 0 }), "E-MBC-018");
    case(&|m| m.blocks[0].fuel = 2, "E-MBC-019");
    case(&|m| m.code[10] = abx(Op::SetG, 0, 0), "E-MBC-025");
    case(&|m| {
        m.code[1] = abc(Op::Call, 0, 1, 0);
        m.blocks[0].fuel = 6;
    }, "E-MBC-026");
    case(&|m| {
        m.code[18] = abc(Op::Call, 0, 3, 0);
        m.blocks[5].fuel = 5;
    }, "E-MBC-020");
    case(&|m| m.code[2] = abx(Op::LoadK, 2, 1), "E-MBC-014");
    case(&|m| m.code[5] = abx(Op::SetG, 1, 1), "E-MBC-015");
    case(&|m| m.code[3] = abc(Op::Add, 1, 1, 3), "E-MBC-013");
    case(&|m| m.code[6] = abx(Op::LoadI, 0, 0), "E-MBC-021");
    case(&|m| m.max_stack = 8, "E-MBC-007");
    case(&|m| m.entries[2].kind = EntryKind::Touch, "E-MBC-010");
    assert_eq!(code_of(&valid(), &Policy { granted: GRANTED.minus(CapSet::of(&[Cap::Rand])), ..p }), Err("E-MBC-024"));
    assert_eq!(code_of(&valid(), &Policy { host: HostId::KeyboardTheme, ..p }), Err("E-MBC-005"));

    // Rule 7 (G-11): back-edge blocks must charge >= 2 fuel; JMP_BACK must jump backward.
    case(&|m| {
        m.code[4] = abx(Op::JmpBack, 0, 3);
        m.blocks[1].fuel = 1;
    }, "E-MBC-029");
    case(&|m| {
        m.code[4] = abx(Op::JmpBack, 0, 4);
        m.blocks.insert(2, Block { start: 4, fuel: 0 });
        m.blocks[1].fuel = 1;
    }, "E-MBC-029");
    case(&|m| {
        // Lone LOOP block with fuel 1 violates rule 7.
        m.blocks.insert(2, Block { start: 4, fuel: 1 });
        m.blocks[1].fuel = 1;
    }, "E-MBC-029");
    case(&|m| {
        m.code[4] = abx(Op::JmpBack, 0, 5);
        m.blocks[1].fuel = 3;
    }, "E-MBC-017");
    // Valid JMP_BACK with fuel >= 2 passes.
    let mut jb = valid();
    jb.code[4] = abx(Op::JmpBack, 0, 3);
    jb.blocks[1].fuel = 3;
    assert_eq!(code_of(&jb, &p), Ok(()));

    // G-12: TIMER cap, slot bounds, and rule-6 view purity.
    let p_time = Policy { granted: GRANTED.with(Cap::Time), ..p };
    let mut tm = valid();
    tm.code[10] = abc(Op::Timer, 0, TimerOp::Active as u8, 0);
    tm.blocks[3].fuel = 10;
    assert_eq!(code_of(&tm, &p), Err("E-MBC-024"));
    assert_eq!(code_of(&tm, &p_time), Ok(()));
    tm.code[10] = abc(Op::Timer, 0, TimerOp::After as u8, 0);
    assert_eq!(code_of(&tm, &p_time), Err("E-MBC-025"));
    tm.code[10] = abc(Op::Timer, 0, TimerOp::Active as u8, 8);
    assert_eq!(code_of(&tm, &p_time), Err("E-MBC-015"));
}

/// xorshift64*: deterministic, no dependency.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Arbitrary bytes, headers with random sections, and byte-level and
/// word-level mutations of a valid module: none may panic. Whatever is
/// accepted must re-encode to the same bytes.
#[test]
fn fuzz_verify() {
    let p = policy();
    let mut rng = Rng(0x4D42_4331_6D65_7721);
    let seed = encode(&valid());
    let ops: Vec<u8> = Op::ALL.iter().map(|o| *o as u8).collect();
    let mut accepted = 0;
    for i in 0..200_000 {
        let bytes: Vec<u8> = match i % 4 {
            0 => (0..rng.below(4096)).map(|_| rng.next() as u8).collect(),
            1 => {
                let mut b = seed[..40].to_vec();
                b.extend((0..rng.below(2048)).map(|_| rng.next() as u8));
                b
            }
            2 => {
                let mut b = seed.clone();
                for _ in 0..1 + rng.below(4) {
                    let at = rng.below(b.len());
                    b[at] = rng.next() as u8;
                }
                b
            }
            _ => {
                let mut m = valid();
                for _ in 0..1 + rng.below(3) {
                    let at = rng.below(m.code.len());
                    let op = ops[rng.below(ops.len())];
                    m.code[at] = u32::from(op) | (rng.next() as u32 & 0x0303_0300);
                }
                encode(&m)
            }
        };
        if let Ok(v) = verify(&bytes, &p) {
            let m = v.module();
            assert_eq!(encode(m), bytes);
            // Rule 7 invariant: every verified block containing a back edge charges >= 2 fuel.
            for (bi, blk) in m.blocks.iter().enumerate() {
                let end = m.blocks.get(bi + 1).map_or(m.code.len() as u32, |n| n.start);
                let mut pc = blk.start;
                while pc < end {
                    let op = Op::from_byte((m.code[pc as usize] & 0xFF) as u8).unwrap();
                    if matches!(op, Op::Loop | Op::JmpBack) {
                        assert!(blk.fuel >= MIN_BACK_EDGE_FUEL, "back edge at {pc} with fuel {}", blk.fuel);
                    }
                    pc += 1 + u32::from(op.shape().has_ext());
                }
            }
            accepted += 1;
        }
    }
    assert!(accepted > 0, "the mutators never produced a valid module");
}

/// Linear time: the largest legal module (one function of NOPs filling
/// 64 KiB) and a 64 KiB module of one-word blocks verify within a bound far
/// above linear cost and far below anything quadratic in 12 000 words.
#[test]
fn fuzz_verify_largest_inputs_are_linear() {
    let p = policy();
    let words = (MAX_BYTES - 40 - 12 - 4 - 8) / 4;
    let mut code = vec![abc(Op::Nop, 0, 0, 0); words];
    code[words - 1] = abc(Op::Ret, 0, 0, 0);
    let mut m = valid();
    m.consts.clear();
    m.state_slots = 0;
    m.max_stack = 1;
    m.max_depth = 1;
    m.funcs = vec![Func { start: 0, len: words as u32, regs: 1, params: 0, rets: 0 }];
    m.entries = vec![Entry { kind: EntryKind::Tick, view: 0, func: 0 }];
    m.blocks = vec![Block { start: 0, fuel: words as u32 }];
    m.code = code;
    let one_block = encode(&m);
    assert_eq!(one_block.len(), MAX_BYTES);

    // Many blocks: JMP to the next word, each its own block (4 + 8 bytes).
    let words = (MAX_BYTES - 40 - 12 - 4) / 12;
    m.code = (0..words as u16).map(|w| abx(Op::Jmp, 0, w + 1)).collect();
    m.code[words - 1] = abc(Op::Ret, 0, 0, 0);
    m.funcs[0].len = words as u32;
    m.blocks = (0..words as u32).map(|start| Block { start, fuel: 1 }).collect();
    let many_blocks = encode(&m);

    for bytes in [one_block, many_blocks] {
        let started = Instant::now();
        verify(&bytes, &p).unwrap();
        assert!(started.elapsed() < Duration::from_millis(50), "{:?}", started.elapsed());
    }
}
