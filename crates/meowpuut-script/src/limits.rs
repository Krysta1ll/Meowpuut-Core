//! Every compile-time limit of `@meow 8.0`, in one place.
//!
//! Sources: LANGUAGE.md §3.4 (parse-time limits), §14.3 (import pipeline) and
//! §17.2 (global limits). All of them are starting values the specification
//! marks as unverified; changing one is a language change, not a tuning knob.
//! Per-host budgets are not here: they are rows of [`crate::host::PROFILES`].

/// Source size of a file with at least one program-layer item (§3.4).
pub const SOURCE_BYTES_PROGRAM: usize = 128 * 1024;
/// Source size of a file with no program-layer item, the same as the legacy
/// path (§3.4, compatibility rule C2).
pub const SOURCE_BYTES_DATA: usize = 256 * 1024;
/// Program-layer tokens in one file; legacy C shader bodies do not count.
pub const TOKENS: usize = 24_000;
/// Block nesting depth, checked before recursive descent.
pub const BLOCK_DEPTH: usize = 16;
/// Expression nesting depth, checked before recursive descent.
pub const EXPR_DEPTH: usize = 32;
/// AST nodes in one file.
pub const AST_NODES: u32 = 64_000;
/// Type nesting depth (`[[T; N]; M]` is 2).
pub const TYPE_DEPTH: u32 = 4;
/// Flattened size of any single value, in 8-byte slots.
pub const VALUE_SLOTS: u32 = 1024;
/// Working memory of `check` and `fold`, in bytes.
pub const WORK_BYTES: usize = 1024 * 1024;
/// Errors and warnings reported at once (§3.4, §12.1).
pub const DIAGNOSTICS: usize = 10;
/// `N-NRM` records kept at once. Not in the specification: SPEC_NOTES.md, note 5.
pub const NORMALISATION_NOTES: usize = 32;

/// Identifier length, in characters (§3.2).
pub const IDENT_CHARS: usize = 32;
/// String literal length, in Unicode scalar values (§3.2).
pub const STRING_SCALARS: usize = 24;
/// Text literals in one file (§17.2).
pub const TEXT_LITERALS: usize = 16;
/// `keyboard.theme` may write more literals (plan v2.1 §3.6, C6 #11): its `view` text is the author's own.
pub const THEME_TEXT_LITERALS: usize = 64;
/// Length of a fixed array and capacity of a list (§5).
pub const ARRAY_LEN: u32 = 256;
/// Fields of a struct or record (§5).
pub const RECORD_FIELDS: usize = 16;

/// Top-level functions (§6.2).
pub const FUNCTIONS: usize = 64;
/// Call depth (§6.2).
pub const CALL_DEPTH: u32 = 16;
/// Registers of one function (§17.2); the compiler is out of scope, the bound
/// analysis still reports against it.
pub const REGISTERS_PER_FN: u32 = 256;
/// Register stack of one program, in slots (§17.2).
pub const STACK_SLOTS: u32 = 2048;
/// `params` entries (§6.1).
pub const PARAMS: usize = 12;
/// `params` entries of `keyboard.theme` (plan v2.1 §3.6: compile moved to the main app, whose panel lists them).
pub const PARAMS_THEME: usize = 32;

/// The `params` cap of a host.
#[must_use]
pub const fn params_for(host: crate::host::HostId) -> usize {
    match host {
        crate::host::HostId::KeyboardTheme => PARAMS_THEME,
        _ => PARAMS,
    }
}
/// Values of the `glyph` bake axis of `deco.icon` (HOSTS.md §11.2, L§17.3).
pub const GLYPH_VALUES: usize = 32;
/// `save` fields and their flattened `MSB1` cells (§16.5a).
pub const SAVE_FIELDS: usize = 32;
pub const SAVE_CELLS: u32 = 256;
/// Distinct `asset.image` ids in one program, slots `0..3` (§9.5).
pub const IMAGES: usize = 4;
/// Maximum long-edge dimension of a local image in pixels (§9.5, §17.2).
pub const IMAGE_MAX_SIDE: u32 = 2048;
/// Longest side of a streamed animated image (`IMAGE_DEF` kind 1/2): the host keeps two decoded frames of it at most,
/// `2 * 480 * 480 * 4 B` (< 1.9 MiB), the measured cost of streaming (M0 `ANDROID.md` §5).
pub const STREAM_IMAGE_MAX_SIDE: u32 = 480;
/// Maximum encoded PNG bytes per embedded image in a `.meowcart` (§9.5).
pub const IMAGE_CART_MAX_BYTES: usize = 1024 * 1024;
/// Sprites in one file, and the side of one sprite (§9.4).
pub const SPRITES: usize = 16;
pub const SPRITE_SIDE: u16 = 16;
/// Palette entries of one sprite: pixel values `1`–`7` (§9.4).
pub const SPRITE_COLORS: usize = 7;
/// `draw.glyphRow` (CANVAS-LIMITS G-2): glyphs in one row, and pixel-glyph cells per view.
pub const GLYPH_ROW_MAX: u32 = 256;
pub const GLYPH_CELLS_PER_VIEW: u32 = 2048;
/// The wide sprites of `keyboard.canvas` and `web.playground` (CANVAS-LIMITS G-3):
/// 32 of at most 32×32, pixel values `1`–`9` and `a`–`f`, fixed colours allowed.
pub const SPRITES_WIDE: usize = 32;
pub const SPRITE_SIDE_WIDE: u16 = 32;
pub const SPRITE_COLORS_WIDE: usize = 15;

/// What one host lets a `sprite` item be (§9.4; CANVAS-LIMITS G-3).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SpriteCaps {
    pub count: usize,
    pub side: u16,
    pub colors: usize,
    /// Palette entries may be colour literals and `zj.*` colours, not only `kit.*`.
    pub fixed_colors: bool,
}

/// The sprite limits of `host`. Only the two hosts that run the canvas's programs widen them;
/// every other host, `keyboard.theme` among them, keeps the 16×16, 7-colour, kit-only sprite.
#[must_use]
pub const fn sprite_caps(host: crate::host::HostId) -> SpriteCaps {
    match host {
        crate::host::HostId::KeyboardCanvas | crate::host::HostId::WebPlayground => SpriteCaps {
            count: SPRITES_WIDE,
            side: SPRITE_SIDE_WIDE,
            colors: SPRITE_COLORS_WIDE,
            fixed_colors: true,
        },
        _ => SpriteCaps { count: SPRITES, side: SPRITE_SIDE, colors: SPRITE_COLORS, fixed_colors: false },
    }
}

/// Nesting of the bake-time evaluator: every expression, block and user
/// call on the way from a top-level `let`, slot or generator header to the
/// deepest point it reaches, counted together (LANGUAGE.md §3.4).
/// Each level is a native stack frame of `fold`; the value keeps the whole
/// pipeline within a 256 KiB thread stack (`tests/stack_budget.rs`).
pub const EVAL_DEPTH: u32 = 160;

/// Iterations of a single loop (§6.3).
pub const LOOP_ITERATIONS: u64 = 4096;
/// Frames run before the poster, `cart.poster` (§8.5).
pub const POSTER_FRAMES: u32 = 300;
/// Seconds of the motion poster, `cart.posterLoop` (`keyboard.canvas`, CANVAS-LIMITS G-11; 0 = static poster only).
pub const POSTER_LOOP_SECONDS: u32 = 6;

/// Shader: iterations per pixel, fuel per pixel, array length (§10.1).
pub const SHADER_ITERATIONS: u64 = 64;
pub const SHADER_FUEL: u64 = 2000;
/// The same for a deck shader that reads the page and the presses, which no imported skin can (`E-SHD-006`).
pub const LIVE_SHADER_FUEL: u64 = 6000;
pub const SHADER_ARRAY_LEN: u32 = 16;
/// Distinct functions used as a `draw.shade` target in one file (§10.5).
pub const SHADE_TARGETS: usize = 4;
/// `draw.shadeShape` instances per view of a running program (HOSTS.md §3.1).
pub const SHADE_RECTS: u32 = 160;
/// Distinct (`voice`, `scale`) pairs of `sfx.note` in one file (CANVAS.md §9.2).
pub const NOTE_VOICES: usize = 2;

/// Draw-side limits the checker can see statically (§16.4, §17.2).
pub const TRANSFORM_DEPTH: u32 = 8;
pub const CLIP_DEPTH: u32 = 4;
pub const POLY_POINTS: u32 = 16;
pub const A11Y_PER_VIEW: u32 = 1;
pub const A11Y_GLYPHS: u32 = 48;
/// Rich multi-line text limits (`LANGUAGE.md` §16.4b, §17.2; `CANVAS.md` §8.10).
pub const TEXT_BOX_BYTES: usize = 1024;
pub const TEXT_BOX_LINES: usize = 32;
pub const TEXT_BOX_SPANS: usize = 8;
/// Digits one `fmt` placeholder or `draw.number` prints (§7 step 13, §11.4).
pub const NUMBER_DIGITS: u32 = 6;
pub const NUMBER_GLYPHS_PER_VIEW: u32 = 32;

/// `draw.field` (字景 glyph field, HOSTS.md §5.10 item 8): the type cell in
/// points, layers drawn per call, calls per file, and the cells of all calls
/// together counted over `FIELD_BOX` — the largest keyboard box a host lays
/// out (iPad Pro 13" landscape, 1376 × 420 pt) — so the budget holds on every
/// device whatever `w` and `h` are at run time. A field of cell 6 and 8 layers
/// on that box (128 800 cells) fits; finer cells pay with fewer layers.
pub const FIELD_CELL_MIN: u32 = 4;
pub const FIELD_CELL_MAX: u32 = 48;
pub const FIELD_PASSES: u32 = 8;
pub const FIELD_CALLS: usize = 2;
pub const FIELD_BOX: (u32, u32) = (1376, 420);
pub const FIELD_CELLS: u64 = 131_072;

/// Shared fuel of constant folding, slots, generators and one `BakeTheme` bake
/// (§14.3).
pub const COMPILE_FUEL: u64 = 6_000_000;
/// Shared fuel of all bakes of one contrast sampling, apart from the compile
/// budget (§8.4a, §17 table).
pub const CONTRAST_FUEL: u64 = 4_000_000;
/// Points sampled per ranged `num` param: min, max, default and five between
/// (§8.4a).
pub const CONTRAST_POINTS: usize = 8;
/// Lines all generators of one file may expand to (§14.3).
pub const GENERATED_LINES: usize = 64;
/// Legacy list-block limits, applied while expanding (§14.3; `ugc_schema.rs`).
pub const MOTIFS: usize = 8;
pub const VECTOR_LAYERS: usize = 16;
pub const RIG_NODES: usize = 12;

/// did-you-mean: candidates compared and the largest edit distance (§14.3).
pub const SUGGEST_CANDIDATES: usize = 256;
pub const SUGGEST_DISTANCE: usize = 2;

// G-07: particles (CANVAS.md §8.12, LANGUAGE.md §17.2–17.3a).
/// Particle pools (`list<Particle, N>`) of one program.
pub const PARTICLE_POOLS: usize = 2;
/// Capacity of all pools together on the most generous host; also the most
/// instances one `PARTICLES` op carries.
pub const PARTICLES_MAX: u32 = 512;
/// Particles one `particles.emit` adds at most (G-13).
pub const PARTICLE_EMIT_MAX: u32 = 64;
/// Particle instances one `view` may emit, over all `PARTICLES` ops.
pub const PARTICLE_INSTANCES_PER_VIEW: u32 = 4 * PARTICLES_MAX;
/// State cells the pools may add on top of the host's `state` budget:
/// 7 per particle plus one length cell per pool.
pub const PARTICLE_POOL_SLOTS: u32 = 7 * PARTICLES_MAX + PARTICLE_POOLS as u32;

/// Total arithmetic saturates to plus or minus this (§6.5).
pub const SATURATION: f64 = 1e15;

// --- G-08: Paths (`draw.path` / `MDL1` `PATH_EX 0x4B`, L§16.4b, L§17.2, L§17.3a) ---
pub const PATH_VERBS: usize = 4096;
pub const PATH_POINTS: usize = 12_288;
pub const PATH_VIEW_POINTS_DEFAULT: u32 = 16_384;

// ---- G-15 haptic.pattern & fx_table limits (CANVAS.md §9.2) ----
/// Combined `fx_table` entries (synth patches + haptic patterns) per module.
pub const FX_TABLE_MAX: usize = 64;
/// Maximum segments in one `haptic.pattern`.
pub const HAPTIC_PATTERN_SEGS: u32 = 16;
/// Maximum total duration (seconds) of one `haptic.pattern`.
pub const HAPTIC_PATTERN_MAX_SECS: f64 = 2.0;
/// Minimum continuous `"buzz"` segment duration (seconds).
pub const HAPTIC_BUZZ_MIN_DUR: f64 = 0.01;
/// Maximum continuous `"buzz"` segment duration (seconds).
pub const HAPTIC_BUZZ_MAX_DUR: f64 = 0.5;
/// `haptic.tap` calls per second (8 before): a finger drawn over bubble wrap pops more than eight a second.
pub const HAPTIC_TAP_RATE_PER_SEC: u8 = 16;
/// Maximum `haptic.pattern` calls per second (CANVAS.md §9.3).
pub const HAPTIC_PATTERN_RATE_PER_SEC: u8 = 2;
/// `sfx.synth` calls per second (CANVAS-LIMITS G-7; 8 before).
pub const SYNTH_RATE_PER_SEC: u8 = 24;
/// Most `haptic.level` value changes a second (refreshes and the stop byte are not counted).
pub const HAPTIC_LEVEL_CHANGES_PER_SEC: u8 = 8;
/// While a `haptic.level` is non-zero it is re-sent this often (ms); the host's 200 ms TTL is only a safety net.
pub const HAPTIC_LEVEL_REFRESH_MS: u64 = 100;

// G-18: opt-in device motion (`CANVAS.md` §7.5, `LANGUAGE.md` §16.5).
/// Quantized gravity range in `1/16 g` units (`-16..=16` maps to `[-1.0, 1.0]` g).
pub const MOTION_GRAVITY_STEPS: i8 = 16;
/// Maximum frequency at which `motion.*` values may change (`<= 10 Hz`).
pub const MOTION_MAX_HZ: u32 = 10;

// G-21: `pet.outfit` (PET_OUTFIT §2.3, §2.6, §2.7).
/// Static per-pixel fuel of a fabric, `color` and `relief` together.
pub const FABRIC_FUEL: u64 = 1200;
/// Loop iterations per pixel of a fabric, `color` and `relief` together.
pub const FABRIC_ITERATIONS: u64 = 32;
pub const OUTFIT_FABRICS: usize = 4;
pub const OUTFIT_WEARS: usize = 6;
/// Glyphs of `outfit.name` and `garment.name`.
pub const OUTFIT_NAME_GLYPHS: usize = 16;

// G-22: `pet.pattern` (PET_OUTFIT §3.2, §3.6).
pub const PATTERN_PANELS: usize = 16;
pub const PATTERN_PANEL_EDGES: usize = 24;
pub const PATTERN_PANEL_VERBS: usize = 256;
pub const PATTERN_SEAMS: usize = 48;
pub const PATTERN_PINS: usize = 8;
/// Regions of any garment: a library row, a pattern, an `MOF1` layer.
pub const PATTERN_REGIONS: usize = 6;
