//! C ABI of a skin package on the desktop candidate window (`mp_cand_skin_*`, include/meowpuut.h under `MEOWPUUT_GLYPH`).
//!
//! The package is a bundled one (`.mpskinb`) and passes the same checks as on a phone every time it is opened; nothing is
//! installed, so there is no unpacked copy to check again. Of its theme only what a candidate window has is drawn
//! (`meowpuut_kdl::builder::strip`); it is never told what was typed. The companion app calls [`MPCandSkin`] itself.

use std::collections::HashMap;
use std::ffi::{c_char, CString};
use std::panic::{catch_unwind, AssertUnwindSafe};

pub use meowpuut_kdl::builder::strip::{Picture, Plate};
use meowpuut_kdl::builder::strip::{BLEED, Look, StripCats, StripTheme};
use meowpuut_script::drawlist::SceneEvent;
use meowpuut_skin::install::{open_bundled, Client};
use meowpuut_skin::manifest::parse_color;
use meowpuut_skin::revoke::State;
use meowpuut_skin::trust::Policy;
use serde_json::Value;

/// The colours of one tone, `0xRRGGBB`.
#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct MPCandSkinColors {
    /// The card.
    pub paper: u32,
    /// Under the pointer.
    pub paper2: u32,
    /// The words.
    pub ink: u32,
    /// Numbers and tabs.
    pub ink_secondary: u32,
    /// The selected word's fill, top and bottom, where the skin draws no pill of its own.
    pub pill: [u32; 2],
    /// The selected word.
    pub pill_text: u32,
    /// The line under the chosen tab.
    pub accent: u32,
    /// The selected word's fill when the system asks for more contrast; its text is white.
    pub contrast_pill: u32,
}

/// When and for what display a picture is drawn.
#[repr(C)]
#[derive(Clone, Copy, PartialEq)]
pub struct MPCandSkinLook {
    /// 1 for the dark tone.
    pub dark: i32,
    /// 0 to 24, with its part gone.
    pub hour: f32,
    /// The local date.
    pub year: u32,
    /// 1 to 12.
    pub month: u32,
    /// 1 to 31.
    pub day: u32,
    /// Pixels a point.
    pub scale: f32,
}

/// Premultiplied BGRA bytes, row by row; valid until the next call on the skin.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPCandSkinPicture {
    /// Pixels.
    pub width: u32,
    /// Pixels.
    pub height: u32,
    /// `width * height`.
    pub pixels: *const u32,
    /// 1: a plate drawn smaller than asked. Its middle column (and, under many rows, its middle row) is stretched to the
    /// size wanted, whatever that is while the rest of the look and a row's height stay.
    pub stretches: i32,
}

/// The cats as they are now and where they go.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct MPCandSkinCats {
    /// The picture.
    pub picture: MPCandSkinPicture,
    /// Its size in points.
    pub width: f32,
    /// Points.
    pub height: f32,
    /// From the row's right edge in to the picture's right edge.
    pub right: f32,
    /// From the row's top down to the picture's top; negative: it stands over the row.
    pub top: f32,
    /// Milliseconds until the next one is due: 0 at once, -1 not before something happens.
    pub wait: f32,
}

/// Points a plate's picture goes past its box on every side.
pub const MP_CAND_SKIN_BLEED: f32 = BLEED;

/// Opaque handle (`MPCandSkin` in C).
pub struct MPCandSkin {
    theme: StripTheme,
    id: CString,
    revision: u32,
    names: [CString; 4],
    colors: [MPCandSkinColors; 2],
    /// The last picture of each kind given out, with what it was asked for.
    plates: [Option<(f32, f32, MPCandSkinLook, (Picture, bool))>; 3],
    cats: Option<(f32, i32, f32, Option<StripCats>)>,
    /// The last picture of the cats.
    pub cat: Picture,
}

impl MPCandSkin {
    /// Every check of a bundled package, then its theme; `None` when it is refused or not made for `client`.
    pub fn open(package: &[u8], client: &str) -> Option<Self> {
        let opened = open_bundled(package, &State::default(), &Policy::from_build(), &Client::parse(client).ok()?).ok()?;
        let files: HashMap<&str, &[u8]> = opened.skin.files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        let manifest: Value = serde_json::from_slice(files.get("manifest.json")?).ok()?;
        let source = std::str::from_utf8(files.get(format!("{}.meow", manifest["mew"]["theme"].as_str()?).as_str())?).ok()?;
        let theme = StripTheme::new(source, |id| files.get(format!("{}.webp", id.strip_prefix("img:")?).as_str()).map(|d| d.to_vec())).ok()?;
        let name = |lang| CString::new(opened.skin.names.get(lang).or(opened.skin.names.get("hant")).cloned().unwrap_or_default()).ok();
        Some(Self {
            theme,
            id: CString::new(opened.header.id.clone()).ok()?,
            revision: opened.header.rev,
            names: [name("hant")?, name("hans")?, name("ja")?, name("en")?],
            colors: [colors(&manifest["palette"], "light")?, colors(&manifest["palette"], "dark")?],
            plates: [None, None, None],
            cats: None,
            cat: Picture { width: 0, height: 0, pixels: Vec::new() },
        })
    }

    /// Its id and revision.
    pub fn id(&self) -> (&str, u32) {
        (self.id.to_str().expect("made from a str"), self.revision)
    }

    /// Its name in 繁體中文, 简体中文, 日本語 and English.
    pub fn names(&self) -> [&str; 4] {
        self.names.each_ref().map(|n| n.to_str().expect("made from a str"))
    }

    /// The colours by day and by night.
    pub fn colors(&self) -> [MPCandSkinColors; 2] {
        self.colors
    }

    /// The picture for a box, with `MP_CAND_SKIN_BLEED` round it, and whether it is a smaller one to be stretched.
    pub fn plate(&mut self, plate: Plate, w: f32, h: f32, look: MPCandSkinLook) -> Option<(&Picture, bool)> {
        let kept = &mut self.plates[plate as usize];
        if !kept.as_ref().is_some_and(|k| (k.0, k.1, k.2) == (w, h, look)) {
            *kept = Some((w, h, look, self.theme.plate(plate, w, h, look.into()).ok()??));
        }
        kept.as_ref().map(|(.., (picture, stretches))| (picture, *stretches))
    }

    /// The cats after `act`; the picture's pointer holds until the next call.
    pub fn cats(&mut self, act: u32, row: f32, look: MPCandSkinLook, now: f64) -> Option<MPCandSkinCats> {
        // The cats do not follow the sun: only another tone, row or display asks for a new list.
        if !self.cats.as_ref().is_some_and(|c| (c.0, c.1, c.2) == (row, look.dark, look.scale)) {
            self.cats = Some((row, look.dark, look.scale, self.theme.cats(row, look.into(), now).ok()?));
        }
        let cats = self.cats.as_mut()?.3.as_mut()?;
        match act {
            1 => {
                cats.tell(SceneEvent::Down { key: 0, x: 0.0 }, now);
                cats.tell(SceneEvent::Up { key: 0 }, now);
            }
            2 => cats.tell(SceneEvent::Pick, now),
            3 => cats.tell(SceneEvent::Delete, now),
            _ => {}
        }
        let (picture, wait) = cats.frame(&self.theme, now);
        self.cat = picture;
        Some(MPCandSkinCats { picture: give(&self.cat), width: cats.size.0, height: cats.size.1, right: cats.place.0, top: cats.place.1, wait: wait.unwrap_or(-1.0) })
    }
}

impl From<MPCandSkinLook> for Look {
    fn from(l: MPCandSkinLook) -> Self {
        Self { dark: l.dark != 0, hour: l.hour, date: (l.year as u16, l.month as u8, l.day as u8), scale: l.scale }
    }
}

fn give(p: &Picture) -> MPCandSkinPicture {
    MPCandSkinPicture { width: p.width, height: p.height, pixels: p.pixels.as_ptr(), stretches: 0 }
}

fn colors(palette: &Value, tone: &str) -> Option<MPCandSkinColors> {
    let hex = |v: &Value| parse_color(v.as_str()?).map(|[r, g, b]| u32::from_be_bytes([0, r, g, b]));
    let t = &palette[tone];
    Some(MPCandSkinColors {
        paper: hex(&t["paper"])?,
        paper2: hex(&t["paper2"])?,
        ink: hex(&t["ink"])?,
        ink_secondary: hex(&t["inkSecondary"])?,
        pill: [hex(&t["pill"][0])?, hex(&t["pill"][1])?],
        pill_text: hex(&t["pillText"])?,
        accent: hex(&t["accent"])?,
        contrast_pill: hex(&palette["contrastPill"])?,
    })
}

/// # Safety
/// `skin` NULL or a live handle, not aliased.
#[allow(unsafe_code)]
unsafe fn with<R>(skin: *mut MPCandSkin, none: R, f: impl FnOnce(&mut MPCandSkin) -> R) -> R {
    // SAFETY: forwarded contract.
    let Some(skin) = (unsafe { skin.as_mut() }) else { return none };
    catch_unwind(AssertUnwindSafe(|| f(skin))).unwrap_or(none)
}

/// Checks a `.mpskinb` and reads it. `client`: `"macos/<major>.<minor>"` or `"windows/<major>.<minor>"`. NULL when the package is
/// refused, is not made for this client or holds no theme.
///
/// # Safety
/// `package` is readable for `len` bytes; `client` is NUL-terminated.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_skin_open(package: *const u8, len: usize, client: *const c_char) -> *mut MPCandSkin {
    if package.is_null() || client.is_null() {
        return std::ptr::null_mut();
    }
    // SAFETY: forwarded contract.
    let package = unsafe { std::slice::from_raw_parts(package, len) };
    // SAFETY: forwarded contract.
    let client = unsafe { std::ffi::CStr::from_ptr(client) };
    let skin = catch_unwind(|| MPCandSkin::open(package, client.to_str().ok()?)).ok().flatten();
    skin.map_or(std::ptr::null_mut(), |s| Box::into_raw(Box::new(s)))
}

/// # Safety
/// `skin` NULL or a live handle, freed at most once.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_skin_free(skin: *mut MPCandSkin) {
    if !skin.is_null() {
        // SAFETY: a live Box from `mp_cand_skin_open`, freed once.
        drop(unsafe { Box::from_raw(skin) });
    }
}

/// Its name (`language` 0 繁體中文, 1 简体中文, 2 日本語, 3 English), or its id (`language` 4). Valid as long as the skin.
///
/// # Safety
/// `skin` NULL or live.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_skin_name(skin: *mut MPCandSkin, language: u32) -> *const c_char {
    // SAFETY: forwarded contract.
    unsafe { with(skin, std::ptr::null(), |s| s.names.get(language as usize).unwrap_or(&s.id).as_ptr()) }
}

/// # Safety
/// `skin` NULL or live; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_skin_colors(skin: *mut MPCandSkin, dark: i32, out: *mut MPCandSkinColors) {
    // SAFETY: forwarded contract.
    let colors = unsafe { with(skin, MPCandSkinColors::default(), |s| s.colors[usize::from(dark != 0)]) };
    // SAFETY: forwarded contract.
    if let Some(out) = unsafe { out.as_mut() } {
        *out = colors;
    }
}

/// What goes under the words (`kind` 0: one row of them; 1: the selected one; 2: many rows), for a `w` × `h` point box; the picture has
/// `MP_CAND_SKIN_BLEED` more on every side. 1 when drawn, 0 when the skin
/// leaves it to the client.
///
/// # Safety
/// `skin` NULL or live; `look` NULL or readable; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_skin_plate(skin: *mut MPCandSkin, kind: u32, w: f32, h: f32, look: *const MPCandSkinLook, out: *mut MPCandSkinPicture) -> i32 {
    // SAFETY: forwarded contract.
    let (Some(&look), Some(out)) = (unsafe { look.as_ref() }, unsafe { out.as_mut() }) else { return 0 };
    let plate = match kind {
        0 => Plate::Bar,
        1 => Plate::Pill,
        _ => Plate::Panel,
    };
    // SAFETY: forwarded contract.
    let Some(picture) = (unsafe { with(skin, None, |s| s.plate(plate, w, h, look).map(|(p, stretches)| MPCandSkinPicture { stretches: i32::from(stretches), ..give(p) })) }) else { return 0 };
    *out = picture;
    1
}

/// Tells the cats what happened since the last call (`act` 0 nothing, 1 a key, 2 a word chosen, 3 a delete) and draws them over a
/// row `row` points high. `now` is any clock in milliseconds that does not go back. 1 when drawn, 0 when the skin has none.
///
/// # Safety
/// `skin` NULL or live; `look` NULL or readable; `out` NULL or writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_cand_skin_cats(skin: *mut MPCandSkin, act: u32, row: f32, look: *const MPCandSkinLook, now: f64, out: *mut MPCandSkinCats) -> i32 {
    // SAFETY: forwarded contract.
    let (Some(&look), Some(out)) = (unsafe { look.as_ref() }, unsafe { out.as_mut() }) else { return 0 };
    // SAFETY: forwarded contract.
    let Some(cats) = (unsafe { with(skin, None, |s| s.cats(act, row, look, now)) }) else { return 0 };
    *out = cats;
    1
}
