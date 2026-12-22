//! `meowpuut-garment`: the garment baker of Mew layer 2 (OUTFITS §2,
//! PET_OUTFIT §3). A checked `pet.pattern` — panels, seams, pins, cloths —
//! is meshed, sewn and draped on each cat, thickened with real construction
//! detail, skinned to the cat's rig, given spring chains and LODs, and
//! written as an `MGA1` asset.
//!
//! The bake is bit-identical on every platform and thread count (OUTFITS
//! §2.3): f64 with only `+ - * /` and `sqrt`, fixed step and iteration
//! counts, ordered parallel maps and no parallel reductions, stable sorts,
//! quantised output. clippy.toml bans the calls that would break this.
#![deny(clippy::disallowed_methods)]

pub mod body;
mod bvh;
mod collider;
mod detail;
mod finish;
pub mod fixture;
mod glb;
mod lod;
mod math;
mod mesh2d;
mod panel;
mod par;
mod skin;
mod solver;

use std::sync::atomic::{AtomicBool, Ordering};

use meowpuut_script::outfit::gar::{self, GarInfo};
use meowpuut_script::outfit::pattern::Pattern;
use meowpuut_script::outfit::tables::{Cat, Slot};
use sha2::{Digest, Sha256};

use body::Body;

/// Bumps only when the output bits change (OUTFITS §2.5).
pub const BAKER_VERSION: u16 = 1;
/// `MGA1` container version (the header written by [`bake`]).
pub const MGA1_VERSION: u16 = 1;
/// Cloth vertices one cat's drape may use (OUTFITS §2.4).
const SIM_VERTS: usize = 6000;
/// The three mesh resolutions, m (PET_OUTFIT §3.6).
const EDGES: [f64; 3] = [0.004, 0.006, 0.008];
/// LOD0 vertices of one garment (PET_OUTFIT §2.7).
const LOD0_VERTS: usize = 3000;
const LOD2_TRIS: usize = 600;

/// `E-BAKE-001..005` (PET_OUTFIT §3.7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    Seam = 1,
    Band = 2,
    Stretch = 3,
    Pose = 4,
    Budget = 5,
}

impl Code {
    pub fn id(self) -> &'static str {
        ["E-BAKE-001", "E-BAKE-002", "E-BAKE-003", "E-BAKE-004", "E-BAKE-005"][self as usize - 1]
    }

    /// The short label the apps show.
    pub fn title(self) -> &'static str {
        ["縫線沒有合攏", "超出衣層範圍", "布料太緊", "動作時穿模", "超出預算"][self as usize - 1]
    }
}

/// Why a pattern does not bake, with what to change (for the AI repair loop).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BakeError {
    pub code: Code,
    pub cat: Cat,
    pub message: String,
    pub hint: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Bake(BakeError),
    Cancelled,
    /// The caller's bodies do not fit the patterns: no pack for a cat the
    /// pattern is for, or a pack [`body::parse`] does not read.
    Bodies(&'static str),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Baked {
    /// The asset; its last 32 bytes are `id`.
    pub mga1: Vec<u8>,
    /// SHA-256 of everything before it: the `gar:<id>` of PET_OUTFIT §3.8.
    pub id: [u8; 32],
    /// The `MGI1` record the app keeps beside the asset.
    pub info: GarInfo,
}

fn lod0_tris(slot: Slot) -> usize {
    match slot {
        Slot::Head | Slot::Tail | Slot::Feet => 1500,
        Slot::Body | Slot::Outer | Slot::Neck => 4000,
    }
}

fn one_cat(pattern: &Pattern, body: &Body, progress: &mut dyn FnMut(f32), cancel: &AtomicBool) -> Result<(Vec<u8>, glb::Stats, skin::Skin), Failure> {
    let cat = pattern.cat;
    let budget = |message: String, hint: &str| Failure::Bake(BakeError { code: Code::Budget, cat, message, hint: hint.to_string() });
    // Stage 3: the finest of the three resolutions the drape can afford.
    let mut sheet = None;
    let mut counts = Vec::new();
    for h in EDGES {
        let s = panel::mesh(pattern, h).map_err(|e| {
            let name = &pattern.panels[e.panel].name;
            budget(format!("panel `{name}` has details finer than the {} mm mesh", h * 1000.0), &format!("simplify the outline of `{name}`: no notch or strip narrower than 1 cm."))
        })?;
        counts.push(s.flat.len());
        if s.flat.len() <= SIM_VERTS {
            sheet = Some(s);
            break;
        }
    }
    let sheet = sheet.ok_or_else(|| {
        budget(
            format!("the garment needs {} / {} / {} cloth vertices at 4 / 6 / 8 mm; the limit is {SIM_VERTS}", counts[0], counts[1], counts[2]),
            "use less cloth: smaller or fewer panels.",
        )
    })?;
    progress(0.02);

    // Stages 4–6, in the dress pose (docs/MGB1.md): standing, so the cut and
    // the drape see the body a garment is fitted on, not the sitting bind pose.
    let coat = collider::Collider::new(body.coat_in(&body.from_rest(body.dress_pose())), body.tris.clone());
    let r_body = pattern.slot.band_mm().0.max(1.0) * 0.001 + 0.0005;
    let start = panel::place(&sheet, pattern, body);
    let x = solver::drape(&sheet, pattern, body, &coat, start, r_body, &mut |f| progress(0.02 + 0.73 * f), cancel).ok_or(Failure::Cancelled)?;
    let fabrics: Vec<solver::Fabric> = pattern.cloths.iter().map(solver::fabric).collect();
    let mut mid = finish::weld(&sheet, pattern, &fabrics, &x);
    finish::check(&sheet, pattern, &coat, &x, &mid).map_err(Failure::Bake)?;
    progress(0.78);

    // Stages 8–10, with the one automatic fix: skinned and inflated in the
    // dress pose, checked and written in the rest pose the rig is bound in.
    let fabric_at = |v: u32| fabrics[usize::from(pattern.panels[usize::from(sheet.panel[v as usize])].cloth)];
    let mut bound = skin::unpose(&mid, &skin::skin(&mid, body, &coat, &fabric_at), body);
    let mut report = skin::pose_check(&bound.0, &bound.1, body);
    if cancel.load(Ordering::Relaxed) {
        return Err(Failure::Cancelled);
    }
    let failing = report.failing();
    if !failing.is_empty() {
        skin::inflate(&mut mid, &coat, &failing);
        bound = skin::unpose(&mid, &skin::skin(&mid, body, &coat, &fabric_at), body);
        report = skin::pose_check(&bound.0, &bound.1, body);
    }
    let (rest_mid, skinned) = bound;
    if let Some((clip, sample, what)) = report.first {
        let name = &body.clips[clip].name;
        return Err(Failure::Bake(BakeError {
            code: Code::Pose,
            cat,
            message: format!("the garment {what} in clip `{name}` at sample {sample}"),
            hint: "keep panels off the ears and eyes, and give the garment more ease where the body bends (neck, shoulders, hips).".to_string(),
        }));
    }
    progress(0.92);
    if cancel.load(Ordering::Relaxed) {
        return Err(Failure::Cancelled);
    }

    // Stages 7 and 11.
    let detail = detail::build(&sheet, pattern, &rest_mid);
    let mut target = lod0_tris(pattern.slot);
    let mut lod0 = lod::simplify(&detail, &detail.faces, target);
    while lod0.len() > target || glb::vertex_count(&lod0) > LOD0_VERTS {
        target = lod0.len().min(target) * 9 / 10;
        let next = lod::simplify(&detail, &lod0, target);
        if next.len() == lod0.len() {
            return Err(budget(
                format!("the garment cannot go under {} triangles and {LOD0_VERTS} vertices; it stops at {}", lod0_tris(pattern.slot), next.len()),
                "use fewer seams and free edges: each carries its own ridge or hem.",
            ));
        }
        lod0 = next;
    }
    let lod1 = lod::simplify(&detail, &lod0, lod0.len() / 2);
    let lod2 = lod::simplify(&detail, &lod1, LOD2_TRIS.min(lod1.len()));
    let (bytes, stats) = glb::write(&detail, &[lod0, lod1, lod2], &skinned, body, &pattern.regions);
    progress(1.0);
    Ok((bytes, stats, skinned))
}

/// Bakes the patterns of one `pet.pattern` source (one per cat, as
/// `meowpuut_script::evaluate_pattern` cuts them to [`Body::measures`] of
/// these `bodies`) on the cats' bodies. The patterns must be every cat the
/// source's `for` names, in that order: an `MGA1` holds each of them, so a
/// missing body (no measurements, so no pattern) is [`Failure::Bodies`].
/// `progress` gets 0..1; raising `cancel` ends the bake with
/// [`Failure::Cancelled`]. `threads` is a private pool's size, or the
/// caller's pool when `None`; it never changes the result.
pub fn bake(
    source: &str,
    patterns: &[Pattern],
    bodies: &[Body],
    threads: Option<usize>,
    progress: &mut (dyn FnMut(f32) + Send),
    cancel: &AtomicBool,
) -> Result<Baked, Failure> {
    let first = patterns.first().ok_or(Failure::Bodies("no pattern to bake"))?;
    // `evaluate_pattern` cuts only the cats it was given measurements for.
    if !patterns.iter().map(|p| p.cat).eq(first.cats.cats().iter().copied()) {
        return Err(Failure::Bodies("no body pack for a cat the pattern is for"));
    }
    let mut fitted = Vec::with_capacity(patterns.len());
    for p in patterns {
        let body = bodies.iter().find(|b| b.cat == p.cat).ok_or(Failure::Bodies("no body pack for a cat the pattern is for"))?;
        fitted.push((p, body));
    }
    let cats = fitted.len() as f32;
    let glbs = par::with_threads(threads, || {
        let mut out = Vec::new();
        for (i, (pattern, body)) in fitted.iter().enumerate() {
            out.push(one_cat(pattern, body, &mut |f| progress((i as f32 + f) / cats), cancel)?);
        }
        Ok::<_, Failure>(out)
    })?;

    // MGA1 (PET_OUTFIT §3.8), little-endian: "MGA1", version u16, slot u8,
    // `for` u8, region count u8 + (length u8 + UTF-8) each, SHA-256 of the
    // source, MGB1 version u16, baker version u16, cat count u8, then
    // per cat: cat u8, length u32, the `.glb`; then SHA-256 of all of it.
    let mut out = b"MGA1".to_vec();
    out.extend_from_slice(&MGA1_VERSION.to_le_bytes());
    out.extend_from_slice(&[first.slot as u8, first.cats as u8, first.regions.len() as u8]);
    for r in &first.regions {
        out.push(r.len() as u8);
        out.extend_from_slice(r.as_bytes());
    }
    out.extend_from_slice(&Sha256::digest(source.as_bytes()));
    out.extend_from_slice(&body::VERSION.to_le_bytes());
    out.extend_from_slice(&BAKER_VERSION.to_le_bytes());
    out.push(glbs.len() as u8);
    let mut info = GarInfo { hash: [0; 32], slot: first.slot, cats: first.cats, regions: first.regions.clone(), tris: 0, verts: 0, bytes: 0, springs: 0, spring_bones: 0 };
    for ((pattern, _), (glb, stats, skin)) in fitted.iter().zip(&glbs) {
        out.push(pattern.cat as u8);
        out.extend_from_slice(&(glb.len() as u32).to_le_bytes());
        out.extend_from_slice(glb);
        // The record carries the larger cat's numbers.
        info.tris = info.tris.max(stats.tris);
        info.verts = info.verts.max(stats.verts);
        info.bytes = info.bytes.max(stats.bytes);
        info.springs = info.springs.max(skin.chains.len() as u8);
        info.spring_bones = info.spring_bones.max(skin.chains.iter().map(|c| c.points.len() as u8 - 1).max().unwrap_or(0));
    }
    let id: [u8; 32] = Sha256::digest(&out).into();
    out.extend_from_slice(&id);
    info.hash = id;
    Ok(Baked { mga1: out, id, info })
}

/// The `MGI1` bytes of a bake.
pub fn info_bytes(baked: &Baked) -> Vec<u8> {
    gar::encode(&baked.info)
}
