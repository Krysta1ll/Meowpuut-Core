//! The `THM1` container (`docs/mew/THM.md`): header, section directory, content hash and the per-section version
//! rule (a reader takes the current version N and N−1). The sections hosts read (`HINT`, `FEEL`, `ASST`, `FONT`,
//! `SHDR`, `DIAG`) are checked to their byte layout here, so a host may read them as C structs once [`open`] said
//! yes. `MODL`, `LAYO` and `PRMS` are Core's own; their frame is checked here, their bodies by their readers.

use sha2::Digest;

pub const MAGIC: [u8; 4] = *b"THM1";
pub const FORMAT_VERSION: u16 = 1;
pub const HEADER_SIZE: usize = 56;
pub const DIR_ENTRY_SIZE: usize = 16;
pub const MAX_SECTIONS: usize = 16;
/// Header `flags`.
pub const FLAG_BUILTIN: u32 = 1;
pub const FLAG_SNAPSHOT: u32 = 2;
/// Directory `flags`.
pub const SECTION_REQUIRED: u16 = 1;
/// THM.md §6: the THM without its assets.
pub const MAX_BYTES: usize = 1 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Tag(pub [u8; 4]);

impl Tag {
    pub const MODL: Self = Self(*b"MODL");
    pub const LAYO: Self = Self(*b"LAYO");
    pub const HINT: Self = Self(*b"HINT");
    pub const FEEL: Self = Self(*b"FEEL");
    pub const ASST: Self = Self(*b"ASST");
    pub const FONT: Self = Self(*b"FONT");
    pub const SHDR: Self = Self(*b"SHDR");
    pub const PRMS: Self = Self(*b"PRMS");
    pub const DIAG: Self = Self(*b"DIAG");
    pub const SNAP: Self = Self(*b"SNAP");

    #[must_use]
    pub fn as_str(&self) -> &str {
        std::str::from_utf8(&self.0).unwrap_or("????")
    }
}

/// One section this Core knows: its current version and whether a THM must carry it (THM.md §5).
struct Known {
    tag: Tag,
    current: u16,
    required: bool,
}

const KNOWN: [Known; 10] = [
    Known { tag: Tag::MODL, current: 3, required: true },
    Known { tag: Tag::LAYO, current: 1, required: true },
    Known { tag: Tag::HINT, current: 1, required: true },
    Known { tag: Tag::FEEL, current: 1, required: false },
    Known { tag: Tag::ASST, current: 1, required: false },
    Known { tag: Tag::FONT, current: 1, required: false },
    Known { tag: Tag::SHDR, current: 1, required: false },
    Known { tag: Tag::PRMS, current: 1, required: false },
    Known { tag: Tag::DIAG, current: 1, required: false },
    Known { tag: Tag::SNAP, current: 1, required: false },
];

/// Whether this Core reads `version` of `tag`: N and N−1 (THM.md §4), and every older `MODL` schema too, because its
/// decoder keeps one path per schema (schema 1 is the C2 Core's, 2 is the first release's, 3 adds artisans, rigs, scenes
/// and the streamed `motionBg`).
const fn section_readable(tag: Tag, current: u16, version: u16) -> bool {
    version_readable(current, version) || (matches!(tag, Tag::MODL) && version >= 1 && version <= current)
}

/// The version this Core writes for `tag`.
#[must_use]
pub fn current_version(tag: Tag) -> Option<u16> {
    KNOWN.iter().find(|k| k.tag == tag).map(|k| k.current)
}

/// THM.md §4: a reader takes version N and N−1 of each section (there is no version 0).
#[must_use]
pub const fn version_readable(current: u16, version: u16) -> bool {
    version == current || (version >= 1 && version + 1 == current)
}

/// What is wrong with a THM's bytes (`MKD_E_THM_FORMAT`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    Magic,
    FormatVersion(u16),
    HeaderSize(u16),
    ByteLen { header: u32, actual: usize },
    TooLarge(usize),
    SectionCount(u16),
    DirEntrySize(u16),
    HeaderFlags(u32),
    HeaderReserved,
    ContentHash,
    DuplicateTag(Tag),
    SectionFlags { tag: Tag, flags: u16 },
    Misaligned(Tag),
    OutOfBounds(Tag),
    Overlap(Tag),
    PaddingNotZero,
    MissingRequired(Tag),
    /// A section whose body is not the layout THM.md gives it.
    Body { tag: Tag, what: &'static str },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThmError {
    /// `MKD_E_THM_FORMAT`: the container or a known section is malformed.
    Format(Fault),
    /// `MKD_E_THM_VERSION`: a required section is not one this Core reads (unknown tag, or not version N or N−1).
    Version { tag: Tag, version: u16 },
}

impl ThmError {
    /// The `meowpuut.h` code.
    #[must_use]
    pub const fn code(&self) -> i32 {
        match self {
            Self::Format(_) => -31,
            Self::Version { .. } => -32,
        }
    }
}

impl std::fmt::Display for ThmError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Format(fault) => write!(f, "THM1 malformed: {fault:?}"),
            Self::Version { tag, version } => write!(f, "THM1 section {} version {version} is not readable", tag.as_str()),
        }
    }
}

impl std::error::Error for ThmError {}

fn fault(f: Fault) -> ThmError {
    ThmError::Format(f)
}

fn body(tag: Tag, what: &'static str) -> ThmError {
    ThmError::Format(Fault::Body { tag, what })
}

/// One section that [`open`] accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SectionRef {
    pub tag: Tag,
    pub version: u16,
    pub offset: u32,
    pub len: u32,
}

/// A checked THM's directory, without the bytes (the FFI handle keeps the host's mapping beside it).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThmIndex {
    pub flags: u32,
    pub content_hash: [u8; 32],
    /// Known sections at a readable version, in directory order. Optional sections this Core cannot read are absent.
    pub sections: Vec<SectionRef>,
}

impl ThmIndex {
    #[must_use]
    pub fn find(&self, tag: Tag) -> Option<SectionRef> {
        self.sections.iter().copied().find(|s| s.tag == tag)
    }
}

/// A checked THM over borrowed bytes.
#[derive(Clone, Debug)]
pub struct Thm<'a> {
    bytes: &'a [u8],
    index: ThmIndex,
}

impl<'a> Thm<'a> {
    #[must_use]
    pub fn bytes(&self) -> &'a [u8] {
        self.bytes
    }

    #[must_use]
    pub fn index(&self) -> &ThmIndex {
        &self.index
    }

    /// A section's bytes and version; `None` when the THM has no readable section of that tag.
    #[must_use]
    pub fn section(&self, tag: Tag) -> Option<(&'a [u8], u16)> {
        let s = self.index.find(tag)?;
        Some((&self.bytes[s.offset as usize..(s.offset + s.len) as usize], s.version))
    }

    #[must_use]
    pub fn content_hash(&self) -> [u8; 32] {
        self.index.content_hash
    }
}

impl<'a> Thm<'a> {
    /// A THM over bytes whose directory was already checked (`index`): the FFI handle keeps both and does not hash
    /// the file again for every build.
    #[must_use]
    pub fn from_checked(bytes: &'a [u8], index: ThmIndex) -> Self {
        Self { bytes, index }
    }
}

/// Checks a whole THM (header, directory, hash, every host-visible section) and indexes it.
pub fn open(bytes: &[u8]) -> Result<Thm<'_>, ThmError> {
    index(bytes).map(|index| Thm { bytes, index })
}

/// One directory entry as written.
#[derive(Clone, Copy, Debug)]
struct Entry {
    tag: Tag,
    version: u16,
    required: bool,
    offset: u32,
    len: u32,
}

/// The container alone: header, hash, directory, alignment, bounds, padding. No section is judged by its version or
/// body here, so a THM whose required sections this Core cannot read still has its `SNAP` reachable.
fn directory(bytes: &[u8]) -> Result<(u32, [u8; 32], Vec<Entry>), ThmError> {
    let mut r = Reader::new(bytes);
    let short = || fault(Fault::ByteLen { header: 0, actual: bytes.len() });
    if r.take(4).ok_or_else(short)? != MAGIC {
        return Err(fault(Fault::Magic));
    }
    let format_version = r.u16().ok_or_else(short)?;
    if format_version != FORMAT_VERSION {
        return Err(fault(Fault::FormatVersion(format_version)));
    }
    let header_size = r.u16().ok_or_else(short)?;
    if usize::from(header_size) != HEADER_SIZE {
        return Err(fault(Fault::HeaderSize(header_size)));
    }
    let byte_len = r.u32().ok_or_else(short)?;
    if byte_len as usize != bytes.len() || bytes.len() < HEADER_SIZE {
        return Err(fault(Fault::ByteLen { header: byte_len, actual: bytes.len() }));
    }
    if bytes.len() > MAX_BYTES {
        return Err(fault(Fault::TooLarge(bytes.len())));
    }
    let count = r.u16().ok_or_else(short)?;
    if count == 0 || usize::from(count) > MAX_SECTIONS {
        return Err(fault(Fault::SectionCount(count)));
    }
    let entry_size = r.u16().ok_or_else(short)?;
    if usize::from(entry_size) != DIR_ENTRY_SIZE {
        return Err(fault(Fault::DirEntrySize(entry_size)));
    }
    let hash: [u8; 32] = r.take(32).ok_or_else(short)?.try_into().expect("32 bytes");
    let flags = r.u32().ok_or_else(short)?;
    if flags & !(FLAG_BUILTIN | FLAG_SNAPSHOT) != 0 {
        return Err(fault(Fault::HeaderFlags(flags)));
    }
    if r.u32().ok_or_else(short)? != 0 {
        return Err(fault(Fault::HeaderReserved));
    }
    if <[u8; 32]>::from(sha2::Sha256::digest(&bytes[HEADER_SIZE..])) != hash {
        return Err(fault(Fault::ContentHash));
    }

    let dir_end = HEADER_SIZE + usize::from(count) * DIR_ENTRY_SIZE;
    if dir_end > bytes.len() {
        return Err(fault(Fault::ByteLen { header: byte_len, actual: bytes.len() }));
    }
    let mut entries: Vec<Entry> = Vec::with_capacity(usize::from(count));
    let mut cursor = dir_end;
    for _ in 0..count {
        let tag = Tag(r.take(4).ok_or_else(short)?.try_into().expect("4 bytes"));
        let version = r.u16().ok_or_else(short)?;
        let sflags = r.u16().ok_or_else(short)?;
        let offset = r.u32().ok_or_else(short)?;
        let len = r.u32().ok_or_else(short)?;
        if entries.iter().any(|e| e.tag == tag) {
            return Err(fault(Fault::DuplicateTag(tag)));
        }
        if sflags & !SECTION_REQUIRED != 0 {
            return Err(fault(Fault::SectionFlags { tag, flags: sflags }));
        }
        let (start, end) = (offset as usize, offset as usize + len as usize);
        if start % 16 != 0 {
            return Err(fault(Fault::Misaligned(tag)));
        }
        if end > bytes.len() {
            return Err(fault(Fault::OutOfBounds(tag)));
        }
        if start < cursor {
            return Err(fault(Fault::Overlap(tag)));
        }
        if bytes[cursor..start].iter().any(|&b| b != 0) {
            return Err(fault(Fault::PaddingNotZero));
        }
        cursor = end;
        entries.push(Entry { tag, version, required: sflags & SECTION_REQUIRED != 0, offset, len });
    }
    if bytes[cursor..].iter().any(|&b| b != 0) {
        return Err(fault(Fault::PaddingNotZero));
    }
    Ok((flags, hash, entries))
}

fn slice_of(bytes: &[u8], e: Entry) -> &[u8] {
    &bytes[e.offset as usize..(e.offset + e.len) as usize]
}

/// [`open`] without keeping the bytes.
pub fn index(bytes: &[u8]) -> Result<ThmIndex, ThmError> {
    let (flags, content_hash, entries) = directory(bytes)?;
    let mut sections = Vec::with_capacity(entries.len());
    // An `ASST` of a version this Core cannot read is left out on its own; `FEEL` stays (its haptics and cues are
    // whole), only the sound indexes into `ASST` can no longer be checked, and the host cannot read them either.
    let mut asst_unreadable = false;
    for e in entries {
        let known = KNOWN.iter().find(|k| k.tag == e.tag);
        if !known.is_some_and(|k| section_readable(k.tag, k.current, e.version)) {
            if e.required {
                return Err(ThmError::Version { tag: e.tag, version: e.version });
            }
            asst_unreadable |= e.tag == Tag::ASST;
            continue;
        }
        check_section(e.tag, e.version, slice_of(bytes, e))?;
        sections.push(SectionRef { tag: e.tag, version: e.version, offset: e.offset, len: e.len });
    }
    for k in KNOWN.iter().filter(|k| k.required) {
        if !sections.iter().any(|s| s.tag == k.tag) {
            return Err(fault(Fault::MissingRequired(k.tag)));
        }
    }
    let of = |tag| sections.iter().find(|s: &&SectionRef| s.tag == tag).map(|s| &bytes[s.offset as usize..(s.offset + s.len) as usize]);
    if !asst_unreadable {
        check_feel_assets(of(Tag::FEEL), of(Tag::ASST))?;
    }
    Ok(ThmIndex { flags, content_hash, sections })
}

/// The container's `content_hash` after the same container checks as [`snapshot`] (no section is read), for a THM
/// `open` refused with `MKD_E_THM_VERSION`: the crash ledger and the deny list key on it.
pub fn container_hash(bytes: &[u8]) -> Result<[u8; 32], ThmError> {
    directory(bytes).map(|(_, h, _)| h)
}

/// The static snapshot (an `MDL1` list of version ≤ 2: the theme's colours on the default grid), light or dark,
/// from the `SNAP` section. The container is checked (format, hash, directory) but no other section is: this is
/// what a host reads after `MKD_E_THM_VERSION`, when the theme itself cannot be drawn. `Ok(None)`: the THM carries
/// no readable snapshot (the host uses the built-in default).
pub fn snapshot(bytes: &[u8], dark: bool) -> Result<Option<&[u8]>, ThmError> {
    let (_, _, entries) = directory(bytes)?;
    let Some(e) = entries.into_iter().find(|e| e.tag == Tag::SNAP && version_readable(1, e.version)) else { return Ok(None) };
    let s = slice_of(bytes, e);
    let (light, dk) = snap_parts(s)?;
    Ok(Some(if dark { dk } else { light }).filter(|b| !b.is_empty()))
}

pub const SNAP_SIZE: u32 = 16;

/// `SNAP` v1: `u32 struct_size (16)`, `u32 light_len`, `u32 dark_len`, `u32 reserved (0)`, then the two lists, each
/// padded to 4. Fixed positions, independent of every other section's version.
fn snap_parts(s: &[u8]) -> Result<(&[u8], &[u8]), ThmError> {
    let t = Tag::SNAP;
    let mut r = struct_size(t, s, SNAP_SIZE)?;
    let (light, dark) = (r.u32().ok_or_else(|| body(t, "length"))? as usize, r.u32().ok_or_else(|| body(t, "length"))? as usize);
    if r.u32().ok_or_else(|| body(t, "length"))? != 0 {
        return Err(body(t, "reserved"));
    }
    let off_dark = SNAP_SIZE as usize + light.next_multiple_of(4);
    if off_dark + dark.next_multiple_of(4) != s.len() {
        return Err(body(t, "lengths"));
    }
    let (l, d) = (&s[SNAP_SIZE as usize..SNAP_SIZE as usize + light], &s[off_dark..off_dark + dark]);
    for list in [l, d] {
        if !list.is_empty() && (list.len() < 6 || list[..4] != *b"MDL1" || u16::from_le_bytes([list[4], list[5]]) > 2) {
            return Err(body(t, "list"));
        }
    }
    Ok((l, d))
}

/// FEEL's sounds name `ASST` entries: each must exist and be a sound (THM.md §5.2), so a host can index `ASST` with it.
fn check_feel_assets(feel: Option<&[u8]>, asst: Option<&[u8]>) -> Result<(), ThmError> {
    let Some(feel) = feel else { return Ok(()) };
    let t = Tag::FEEL;
    let (sounds, off_sounds) = (usize::from(feel[4]), u32::from_le_bytes([feel[8], feel[9], feel[10], feel[11]]) as usize);
    let entries = asst.map_or(0, |a| usize::from(u16::from_le_bytes([a[4], a[5]])));
    for i in 0..sounds {
        let at = off_sounds + 8 * i;
        let asset = usize::from(u16::from_le_bytes([feel[at], feel[at + 1]]));
        // ASST: 8 B header, then 44 B entries; `kind` is the first byte.
        if asset >= entries || asst.is_none_or(|a| a[8 + asset * ASSET_SIZE] != 1) {
            return Err(body(t, "sound asset"));
        }
    }
    Ok(())
}

/// The frame every section starts with: `u32 struct_size`.
fn struct_size(tag: Tag, s: &[u8], want: u32) -> Result<Reader<'_>, ThmError> {
    let mut r = Reader::new(s);
    match r.u32() {
        Some(v) if v == want => Ok(r),
        _ => Err(body(tag, "struct_size")),
    }
}

fn check_section(tag: Tag, version: u16, s: &[u8]) -> Result<(), ThmError> {
    // Every section is at version 1 today: one layout per tag.
    debug_assert!(version >= 1);
    match tag {
        Tag::HINT => check_hint(s),
        Tag::FEEL => check_feel(s),
        Tag::ASST => check_asst(s),
        Tag::FONT => check_font(s),
        Tag::SHDR => check_shdr(s),
        Tag::DIAG => check_diag(s),
        Tag::SNAP => snap_parts(s).map(|_| ()),
        // Core's own: the frame here, the body in its reader.
        _ => {
            let mut r = Reader::new(s);
            let size = r.u32().ok_or_else(|| body(tag, "frame"))?;
            r.u32().ok_or_else(|| body(tag, "frame"))?;
            if (size as usize) < 8 || size as usize > s.len() {
                return Err(body(tag, "struct_size"));
            }
            Ok(())
        }
    }
}

pub const HINT_SIZE: u32 = 32;
/// `HINT.env_axes` bits THM.md §5.1 names.
pub const ENV_AXES_ALL: u32 = 0x1FF;

fn check_hint(s: &[u8]) -> Result<(), ThmError> {
    let t = Tag::HINT;
    if s.len() != HINT_SIZE as usize {
        return Err(body(t, "length"));
    }
    let mut r = struct_size(t, s, HINT_SIZE)?;
    let motion = r.u8().expect("sized");
    let rate = r.u8().expect("sized");
    let _field_clock_hz = r.u16().expect("sized");
    if motion > 1 {
        return Err(body(t, "motion"));
    }
    if !matches!(rate, 0 | 30 | 60) || (motion == 0 && rate != 0) {
        return Err(body(t, "rate_hz"));
    }
    for _ in 0..8 {
        let q = r.u16().expect("sized");
        if q != 0 && !(205..=358).contains(&q) {
            return Err(body(t, "height_q8"));
        }
    }
    if r.u32().expect("sized") & !ENV_AXES_ALL != 0 {
        return Err(body(t, "env_axes"));
    }
    if r.u32().expect("sized") != 0 {
        return Err(body(t, "reserved"));
    }
    Ok(())
}

fn check_feel(s: &[u8]) -> Result<(), ThmError> {
    let t = Tag::FEEL;
    let short = || body(t, "length");
    let mut r = struct_size(t, s, 16)?;
    let sounds = usize::from(r.u8().ok_or_else(short)?);
    let haptics = usize::from(r.u8().ok_or_else(short)?);
    let cues = usize::from(r.u8().ok_or_else(short)?);
    if r.u8().ok_or_else(short)? != 0 {
        return Err(body(t, "flags"));
    }
    if sounds > 20 || haptics > 8 || cues > 64 {
        return Err(body(t, "counts"));
    }
    let off_sounds = r.u32().ok_or_else(short)? as usize;
    let off_haptics = r.u32().ok_or_else(short)? as usize;
    if off_sounds != 16 + 8 * cues || off_sounds % 4 != 0 {
        return Err(body(t, "off_sounds"));
    }
    for _ in 0..cues {
        let event = r.u8().ok_or_else(short)?;
        let role = r.u8().ok_or_else(short)?;
        let sound = r.u8().ok_or_else(short)?;
        let haptic = r.u8().ok_or_else(short)?;
        let _volume = r.u8().ok_or_else(short)?;
        let pitch = r.u8().ok_or_else(short)?;
        if !(2..=8).contains(&event) || (role > 3 && role != 0xFF) || pitch > 1 || r.u16().ok_or_else(short)? != 0 {
            return Err(body(t, "cue"));
        }
        if (sound != 0xFF && usize::from(sound) >= sounds) || (haptic != 0xFF && usize::from(haptic) >= haptics) {
            return Err(body(t, "cue index"));
        }
    }
    if off_haptics != off_sounds + 8 * sounds {
        return Err(body(t, "off_haptics"));
    }
    for _ in 0..sounds {
        let _asset = r.u16().ok_or_else(short)?;
        if r.u16().ok_or_else(short)? != 0 {
            return Err(body(t, "sound reserved"));
        }
        let gain = r.f32().ok_or_else(short)?;
        if !(0.0..=1.0).contains(&gain) {
            return Err(body(t, "gain"));
        }
    }
    for _ in 0..haptics {
        let segs = r.u8().ok_or_else(short)?;
        if !(1..=16).contains(&segs) || r.take(3).ok_or_else(short)? != [0, 0, 0] {
            return Err(body(t, "haptic"));
        }
        let mut end = 0.0f32;
        for _ in 0..segs {
            let at = r.f32().ok_or_else(short)?;
            let kind = r.u8().ok_or_else(short)?;
            if kind > 1 || r.take(3).ok_or_else(short)? != [0, 0, 0] {
                return Err(body(t, "haptic segment"));
            }
            let strength = r.f32().ok_or_else(short)?;
            let sharp = r.f32().ok_or_else(short)?;
            let dur = r.f32().ok_or_else(short)?;
            let finite = [at, strength, sharp, dur].iter().all(|v| v.is_finite() && *v >= 0.0);
            if !finite || strength > 1.0 || sharp > 1.0 {
                return Err(body(t, "haptic segment"));
            }
            end = end.max(at + dur);
        }
        if end > 2.0 {
            return Err(body(t, "haptic length"));
        }
    }
    if r.rest() != 0 {
        return Err(body(t, "trailing"));
    }
    Ok(())
}

pub const ASSET_SIZE: usize = 44;

fn check_asst(s: &[u8]) -> Result<(), ThmError> {
    let t = Tag::ASST;
    let short = || body(t, "length");
    let mut r = struct_size(t, s, 8)?;
    let count = usize::from(r.u16().ok_or_else(short)?);
    if usize::from(r.u16().ok_or_else(short)?) != ASSET_SIZE || count > 48 {
        return Err(body(t, "header"));
    }
    if s.len() != 8 + count * ASSET_SIZE {
        return Err(short());
    }
    for _ in 0..count {
        let kind = r.u8().expect("sized");
        let slot = r.u8().expect("sized");
        let flags = r.u16().expect("sized");
        let _len = r.u32().expect("sized");
        let (w, h) = (r.u16().expect("sized"), r.u16().expect("sized"));
        r.take(32).expect("sized");
        let pictured = matches!(kind, 0 | 3);
        if kind > 3 || flags != 0 || (kind == 0 && slot > 19) || (kind != 0 && slot != 0) || (!pictured && (w, h) != (0, 0)) {
            return Err(body(t, "entry"));
        }
    }
    Ok(())
}

pub const FONT_PAGE_PX: u16 = 512;

fn check_font(s: &[u8]) -> Result<(), ThmError> {
    let t = Tag::FONT;
    let short = || body(t, "length");
    let mut r = struct_size(t, s, 24)?;
    let pages = r.u16().ok_or_else(short)?;
    let page_px = r.u16().ok_or_else(short)?;
    let glyphs = r.u32().ok_or_else(short)? as usize;
    let format = r.u8().ok_or_else(short)?;
    let _range = r.u8().ok_or_else(short)?;
    let _em = r.u16().ok_or_else(short)?;
    let off_glyphs = r.u32().ok_or_else(short)? as usize;
    let off_pages = r.u32().ok_or_else(short)? as usize;
    if !(1..=2).contains(&pages) || page_px != FONT_PAGE_PX || glyphs > 4096 || format != 0 {
        return Err(body(t, "header"));
    }
    let page_bytes = usize::from(pages) * usize::from(page_px) * usize::from(page_px);
    if off_glyphs < 24 || off_glyphs % 4 != 0 || off_glyphs + glyphs * 20 > off_pages || off_pages % 16 != 0 || off_pages + page_bytes != s.len() {
        return Err(body(t, "offsets"));
    }
    let mut g = Reader::new(&s[off_glyphs..off_glyphs + glyphs * 20]);
    let mut last: Option<u32> = None;
    for _ in 0..glyphs {
        let cp = g.u32().expect("sized");
        let page = g.u16().expect("sized");
        let (u, v) = (g.u16().expect("sized"), g.u16().expect("sized"));
        let (w, h) = (g.u8().expect("sized"), g.u8().expect("sized"));
        g.take(4).expect("sized");
        let reserved = g.u32().expect("sized");
        if last.is_some_and(|l| l >= cp) || page >= pages || u32::from(u) + u32::from(w) > u32::from(page_px) || u32::from(v) + u32::from(h) > u32::from(page_px) || reserved != 0 {
            return Err(body(t, "glyph"));
        }
        last = Some(cp);
    }
    Ok(())
}

pub const SHADER_DIALECTS: u8 = 3;
/// THM.md §6: per function per dialect.
pub const MAX_SHADER_SOURCE: usize = 8 * 1024;

fn check_shdr(s: &[u8]) -> Result<(), ThmError> {
    let t = Tag::SHDR;
    let short = || body(t, "length");
    let mut r = struct_size(t, s, 12)?;
    let fns = usize::from(r.u8().ok_or_else(short)?);
    let dialects = r.u8().ok_or_else(short)?;
    if fns > 8 || dialects != SHADER_DIALECTS || r.u16().ok_or_else(short)? != 0 {
        return Err(body(t, "header"));
    }
    let off = r.u32().ok_or_else(short)? as usize;
    let n = fns * usize::from(dialects);
    if off != 12 || off + n * 12 > s.len() {
        return Err(body(t, "entries"));
    }
    let mut seen = Vec::with_capacity(n);
    for _ in 0..n {
        let id = r.u16().expect("sized");
        let dialect = r.u8().expect("sized");
        let kind = r.u8().expect("sized");
        let (o, l) = (r.u32().expect("sized") as usize, r.u32().expect("sized") as usize);
        if dialect >= dialects || kind != 16 || seen.contains(&(id, dialect)) {
            return Err(body(t, "entry"));
        }
        seen.push((id, dialect));
        if l > MAX_SHADER_SOURCE || o < off + n * 12 || o + l > s.len() || std::str::from_utf8(&s[o..o + l]).is_err() {
            return Err(body(t, "source"));
        }
    }
    Ok(())
}

fn check_diag(s: &[u8]) -> Result<(), ThmError> {
    let t = Tag::DIAG;
    let mut r = struct_size(t, s, 8)?;
    let len = r.u32().ok_or_else(|| body(t, "length"))? as usize;
    if 8 + len != s.len() || std::str::from_utf8(&s[8..]).is_err() {
        return Err(body(t, "json"));
    }
    Ok(())
}

/// Assembles a THM: sections in the order given, each on a 16-byte boundary, zero padding, hash last.
#[derive(Default)]
pub struct Writer {
    sections: Vec<(Tag, u16, bool, Vec<u8>)>,
}

impl Writer {
    /// A section at the version this Core writes for `tag`.
    pub fn section(&mut self, tag: Tag, required: bool, body: Vec<u8>) {
        let version = current_version(tag).expect("only known sections are written");
        self.section_at(tag, version, required, body);
    }

    /// A section at any version: old-format fixtures in tests.
    pub fn section_at(&mut self, tag: Tag, version: u16, required: bool, body: Vec<u8>) {
        assert!(self.sections.iter().all(|s| s.0 != tag), "one {} section", tag.as_str());
        self.sections.push((tag, version, required, body));
    }

    #[must_use]
    pub fn finish(self, flags: u32) -> Vec<u8> {
        let n = self.sections.len();
        assert!((1..=MAX_SECTIONS).contains(&n));
        let mut out = vec![0u8; HEADER_SIZE + n * DIR_ENTRY_SIZE];
        let mut dir = Vec::with_capacity(n * DIR_ENTRY_SIZE);
        for (tag, version, required, body) in &self.sections {
            out.resize(out.len().next_multiple_of(16), 0);
            dir.extend_from_slice(&tag.0);
            dir.extend_from_slice(&version.to_le_bytes());
            dir.extend_from_slice(&(if *required { SECTION_REQUIRED } else { 0 }).to_le_bytes());
            dir.extend_from_slice(&u32::try_from(out.len()).expect("THM under 4 GiB").to_le_bytes());
            dir.extend_from_slice(&u32::try_from(body.len()).expect("section under 4 GiB").to_le_bytes());
            out.extend_from_slice(body);
        }
        out[HEADER_SIZE..HEADER_SIZE + dir.len()].copy_from_slice(&dir);
        let len = u32::try_from(out.len()).expect("THM under 4 GiB");
        out[0..4].copy_from_slice(&MAGIC);
        out[4..6].copy_from_slice(&FORMAT_VERSION.to_le_bytes());
        out[6..8].copy_from_slice(&(HEADER_SIZE as u16).to_le_bytes());
        out[8..12].copy_from_slice(&len.to_le_bytes());
        out[12..14].copy_from_slice(&(n as u16).to_le_bytes());
        out[14..16].copy_from_slice(&(DIR_ENTRY_SIZE as u16).to_le_bytes());
        out[48..52].copy_from_slice(&flags.to_le_bytes());
        let hash: [u8; 32] = sha2::Sha256::digest(&out[HEADER_SIZE..]).into();
        out[16..48].copy_from_slice(&hash);
        out
    }
}

/// Little-endian appends.
#[derive(Default)]
pub struct Out(pub Vec<u8>);

impl Out {
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn bytes(&mut self, v: &[u8]) {
        self.0.extend_from_slice(v);
    }
    /// `u32` length, then the bytes.
    pub fn blob(&mut self, v: &[u8]) {
        self.u32(u32::try_from(v.len()).expect("blob under 4 GiB"));
        self.bytes(v);
    }
    pub fn pad_to(&mut self, align: usize) {
        self.0.resize(self.0.len().next_multiple_of(align), 0);
    }
}

/// Little-endian reads; `None` past the end.
#[derive(Clone)]
pub struct Reader<'a> {
    s: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    #[must_use]
    pub const fn new(s: &'a [u8]) -> Self {
        Self { s, at: 0 }
    }
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(n)?;
        let v = self.s.get(self.at..end)?;
        self.at = end;
        Some(v)
    }
    fn arr<const N: usize>(&mut self) -> Option<[u8; N]> {
        self.take(N).map(|b| b.try_into().expect("N bytes"))
    }
    pub fn u8(&mut self) -> Option<u8> {
        self.arr::<1>().map(|b| b[0])
    }
    pub fn u16(&mut self) -> Option<u16> {
        self.arr().map(u16::from_le_bytes)
    }
    pub fn u32(&mut self) -> Option<u32> {
        self.arr().map(u32::from_le_bytes)
    }
    pub fn u64(&mut self) -> Option<u64> {
        self.arr().map(u64::from_le_bytes)
    }
    pub fn f32(&mut self) -> Option<f32> {
        self.arr().map(f32::from_le_bytes)
    }
    pub fn f64(&mut self) -> Option<f64> {
        self.arr().map(f64::from_le_bytes)
    }
    pub fn blob(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        self.take(n)
    }
    #[must_use]
    pub const fn rest(&self) -> usize {
        self.s.len() - self.at
    }
    #[must_use]
    pub const fn at(&self) -> usize {
        self.at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reader_takes_the_current_version_and_the_one_before() {
        assert!(version_readable(1, 1));
        assert!(!version_readable(1, 0), "there is no version 0");
        assert!(!version_readable(1, 2));
        assert!(version_readable(3, 3) && version_readable(3, 2));
        assert!(!version_readable(3, 1), "N−2 is not read");
        assert!(!version_readable(3, 4));
    }
}
