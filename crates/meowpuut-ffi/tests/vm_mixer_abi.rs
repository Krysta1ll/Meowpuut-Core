//! Core's one mixer through the C ABI (abi item 12): replays `Tests/mdl1-v2/vectors/g16_mixer.json`
//! byte for byte and proves `mpl_vm_mixer_render` neither allocates nor frees (a counting global
//! allocator armed around each render call, on the calling thread only).
#![cfg(feature = "script-vm")]
#![allow(unsafe_code)]
#![allow(clippy::undocumented_unsafe_blocks, clippy::multiple_unsafe_ops_per_block)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

use meowpuut_ffi::vm::*;
use meowpuut_script::mbc::pcm_hash_fnv1a64;
use serde_json::Value;

struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}
static HEAP_CALLS: AtomicUsize = AtomicUsize::new(0);

fn count() {
    if ARMED.with(Cell::get) {
        HEAP_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        count();
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, p: *mut u8, layout: Layout) {
        count();
        unsafe { System.dealloc(p, layout) }
    }

    unsafe fn realloc(&self, p: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        count();
        unsafe { System.realloc(p, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

fn fnv(samples: &[i16]) -> String {
    format!("0x{:016x}", pcm_hash_fnv1a64(samples))
}

/// `pcm[i]` of the vector through `mpl_vm_synth_pcm`, checked against its samples and hash.
fn synth(entry: &Value) -> Vec<i16> {
    let p = &entry["patch"];
    let f = |k: &str| p[k].as_f64().unwrap();
    let patch = MPLVmSynthPatch {
        wave: p["wave"].as_u64().unwrap() as u8,
        reserved: [0; 7],
        freq: f("freq"),
        to: f("to"),
        attack: f("attack"),
        decay: f("decay"),
        sustain: f("sustain"),
        hold: f("hold"),
        release: f("release"),
        gain: f("gain"),
        cutoff: f("cutoff"),
        vibrato_depth: f("vibrato_depth"),
        vibrato_rate: f("vibrato_rate"),
    };
    let mut pcm = vec![0i16; entry["samples"].as_u64().unwrap() as usize];
    let mut n = 0;
    let semitone = entry["semitone"].as_i64().unwrap() as i32;
    assert_eq!(unsafe { mpl_vm_synth_pcm(&patch, semitone, pcm.as_mut_ptr(), pcm.len(), &mut n) }, MPL_VM_OK);
    assert_eq!(n, pcm.len());
    assert_eq!(fnv(&pcm), entry["fnv1a64"]);
    pcm
}

#[test]
fn g16_mixer_vector_replays_through_the_c_abi_without_allocating() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Tests/mdl1-v2/vectors/g16_mixer.json");
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let pcm: Vec<Vec<i16>> = doc["pcm"].as_array().unwrap().iter().map(synth).collect();
    let mut m: *mut MPLVmMixer = ptr::null_mut();
    let mut renders = 0;
    for op in doc["ops"].as_array().unwrap() {
        match op["op"].as_str().unwrap() {
            "mixer_create" => {
                unsafe { mpl_vm_mixer_destroy(m) };
                m = mpl_vm_mixer_create();
            }
            "mixer_render" => {
                let starts: Vec<MPLVmMixVoice> = op["starts"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| {
                        let (pcm, len) = s["pcm"].as_u64().map_or((ptr::null(), 0), |i| {
                            let p = &pcm[i as usize];
                            (p.as_ptr(), p.len())
                        });
                        MPLVmMixVoice { id: s["id"].as_u64().unwrap(), pcm, len, gain: s["gain"].as_f64().unwrap() as f32 }
                    })
                    .collect();
                let frames = op["frames"].as_u64().unwrap() as usize;
                let volume = op["volume"].as_f64().unwrap() as f32;
                let mut out = vec![0i16; frames];
                let mut ended = vec![0u64; starts.len() + MPL_VM_MIXER_VOICES];
                let mut n = 0;
                HEAP_CALLS.store(0, Ordering::Relaxed);
                ARMED.set(true);
                let rc = unsafe {
                    mpl_vm_mixer_render(
                        m,
                        starts.as_ptr(),
                        starts.len(),
                        volume,
                        out.as_mut_ptr(),
                        frames,
                        ended.as_mut_ptr(),
                        ended.len(),
                        &mut n,
                    )
                };
                ARMED.set(false);
                assert_eq!(HEAP_CALLS.load(Ordering::Relaxed), 0, "render {renders} touched the heap");
                let expect = &op["expect"];
                assert_eq!(i64::from(rc), expect["rc"].as_i64().unwrap(), "render {renders}");
                let want: Vec<u64> = expect["ended"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
                assert_eq!(ended[..n], want, "render {renders} ended");
                let peak = out.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
                assert_eq!(u64::from(peak), expect["peak"].as_u64().unwrap(), "render {renders} peak");
                assert_eq!(fnv(&out), expect["fnv1a64"], "render {renders} samples");
                renders += 1;
            }
            other => panic!("unexpected op {other}"),
        }
    }
    unsafe { mpl_vm_mixer_destroy(m) };
    assert_eq!(renders, 9);
}
