#![forbid(unsafe_code)]
//! 字景 (the glyph skin): the deterministic world model, shared by everything on
//! the PC that shows the landscape in type (the macOS input method, the Windows
//! TSF DLL, the desktop pets, the companion app).
//!
//! This is a port of the Kotlin engine (`Meowpuut/Android/.../ime/glyph`), which
//! the browser prototype (`design-preview/specs/glyph-scenes.template.html`)
//! holds to its numbers: the tests in `tests/` run the prototype's own parity
//! vectors against it.
//!
//! * [`noise`]: hashes and value noise anchored to whole numbers (no randomness).
//! * [`pools`]: the type the land is set in, lightest to heaviest; decision 11's
//!   switch ([`pools::PixelHanzi`]).
//! * [`scenes`]: the twelve places and their layers, stamps and inks.
//! * [`journey`]: committed characters → the place, its length, the rare places.
//! * [`seam`]: how each place meets what is above the keys.
//! * [`theme`]: light or dark, the effects level, the keyboard's layout.
//! * [`world`]: the clock, the keys, the fog, the arrival, the cats' states.
//! * [`spectacle`]: the wind, the storm, the firework, the birds on the candidates.
//! * [`scape`]: the samplers and the picture, drawn into a [`sink::Sink`].
//! * [`engine`]: all of it behind one object, as a platform drives it.
//! * [`night`], [`fore`]: 縱深 (depth, on by default as Android ships it): the
//!   night's own design, and the near corner with what passes in front (its own
//!   list, [`engine::Engine::draw_near`]). The depth passes of the picture are in
//!   `scape`. [`motion`] is the prototype's continuous easing, kept for parity
//!   of the port but not driving the picture: 字景 moves in whole cells.
//! * [`glyphs`]: the type as 1-bit bitmaps of 俐方體 11 at its own 12 px, baked into the crate.
//! * [`mdl1`]: the picture as an `MDL1` draw list (both keyboards' and Nyadeco's replayers), and the
//!   scenes behind Mew's `draw.field`.
//! * [`raster`]: the renderer: the instructions drawn into pixels at a whole `k`.
//! * [`cats`]: the two cats as pixel grids (the prototype's `CATS`), drawn into a [`sink::Sink`].
//! * [`strip`]: the PC's candidate window (FINAL.md §3): the sun behind the selected word, the word its reflection,
//!   the cats on the ridge, the bird; in three layers a platform redraws one at a time, the words left to the
//!   platform's own text stack.
//! * The companion app's pictures (FINAL.md §2): [`scroll`], 行旅 as one long handscroll at three distances, drawn a
//!   tile at a time from the ledger's days (each with the place reached that day), and its 截一段; [`lead`], the
//!   pictures of the scroll's head block; [`board`], the keyboard under your hands on the home page, and the ⌘ map;
//!   [`guide`], the first run's steps. [`page`] is what they draw besides the places (pixel type, stamps, seals,
//!   rollers, 霞, ranges of mountains set in type). They use the pools without 「口日田回目円」
//!   ([`pools::PixelHanzi::Removed`], decision 11), which the phones' parity vectors do not yet.
//!
//! The model reads no clock (ticks are the caller's, and the wall clock is
//! handed in), draws no random number, reads no file, has no `unsafe`, and does
//! not panic on any input: integers wrap as the JVM's do, sizes are clamped
//! ([`theme::MAX_EXTENT`]), and indices are bounded.
//!
//! 縱深 (depth) is [`theme::Theme::deep`], on by default; [`theme::Theme::flat`]
//! is the first-version picture the prototype's parity vectors hold. Not here:
//! the live, display-rate ground (off on Android: "smooth, and so not what 字景
//! wants"), the key ring view and the key art. The cats' sprites are in
//! [`cats`]; the PC's candidate window is [`strip`] (the phone's is the
//! keyboard's bar, drawn by each app).
//!
//! # From the model to pixels: the renderer plan
//!
//! The model's output is a flat list of instructions per frame (平面指令), in
//! points, with ARGB colours: [`sink::DrawOp`] (`Rect`, `Text`, `Erase`,
//! `LayerEnd`), in painting order, plus three small side outputs. A later phase
//! adds a renderer that implements [`sink::Sink`] (or replays a
//! [`sink::DisplayList`]) into an RGBA buffer at integer scale `k` (physical
//! pixels per point, chosen per display as FINAL.md §3 says), without changing
//! the model. Per frame the renderer needs:
//!
//! 1. **The scene list** from [`engine::Engine::draw_scene`]: every coordinate
//!    the first-version picture emits is a multiple of half a point or of the
//!    layer's block, and every block size is a whole number of points, so at
//!    integer `k` a `Rect` covers whole pixels (`x*k .. (x+w)*k`, rounded the
//!    same way at both edges so neighbours meet without seams). `Erase` writes
//!    transparent pixels (the seam). Alpha below opaque (the disc in fog, the
//!    smoke) is a source-over blend.
//! 2. **Glyphs**: `Text { ch, cx, cy, size, mono, color, weight }` is a glyph
//!    centred on (`cx`, `cy`). The renderer looks `ch` up in a 1-bit glyph table
//!    for 俐方體 11 at 12 px multiples (mono face for `mono`), picks the bitmap
//!    for `size * k`, and stamps it in `color` centred on the rounded point.
//!    The model never needs the table: a font that lacks a glyph is answered at
//!    pool-building time ([`pools::Pools::with_fonts`]).
//! 3. **`LayerEnd`** marks where a batching renderer may flush a layer's glyphs.
//! 4. **The tear** ([`scape::Tear`], returned by `draw_scene`): bands of rows to
//!    shift sideways and one band to invert, applied to the finished buffer.
//! 5. **The disc** ([`engine::Engine::disc`]): where the sun or moon is, and
//!    [`engine::Engine::eclipse`], where the keys' own type is cut out of it.
//! 6. **The front frame** ([`engine::Engine::front`]): the cats (pose, face,
//!    position in points, night eyes, after-image), rising words, dust, the
//!    banner: drawn over the land and under the bar and the keys, so the type
//!    with its halo is always the clearest thing (Android 26A035 `KeyboardView`).
//!
//! [`raster::Canvas`] is that renderer, with the type from [`glyphs`] (their
//! documentation has the rounding, the 12 px rule and the pixel format).
//!
//! A frame is drawn only when [`engine::Engine::step`] says it changed, and the
//! clock stops when [`engine::Engine::busy`] is false, so a renderer at rest
//! does no work. The list for one keyboard-sized frame is a few thousand
//! instructions for the first-version picture and some twenty to fifty thousand
//! with depth (its mist, night glow and sky gradation are screens of one- and
//! two-point blocks; Android lays those in from a cache while they do not
//! change, which a renderer may also do). [`scape::Scape::cull`] leaves out
//! cells hidden by land drawn later (same pixels); it is always on with depth.

pub mod board;
pub mod cats;
pub mod earth;
pub mod engine;
pub mod font;
pub mod fore;
pub mod glyphs;
pub mod guide;
pub mod journey;
pub mod lead;
pub mod mdl1;
pub mod motion;
pub mod night;
pub mod noise;
pub mod page;
pub mod pools;
pub mod raster;
pub mod scape;
pub mod scenes;
pub mod seam;
pub mod scroll;
pub mod secrets;
pub mod sink;
pub mod spectacle;
pub mod strip;
pub mod theme;
pub mod vignette;
pub mod world;

pub use engine::{Eclipse, Engine, Key};
pub use mdl1::{field_scene, FieldBase, Mdl1, Mdl1Error, FIELD_SCENES};
pub use glyphs::GlyphTable;
pub use pools::{PixelHanzi, Pools};
pub use raster::Canvas;
pub use scape::Scape;
pub use sink::{DisplayList, DrawOp, Sink};
pub use strip::{Cell, CellIn, Strip};
pub use theme::{Colors, Layout, Poster, Theme};
pub use world::World;
