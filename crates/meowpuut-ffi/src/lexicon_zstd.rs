//! Android lexicon extraction: the APK stores `assets/lexicon/*.bin` as zstd
//! frames (stored, page-aligned) and the app decodes each one once into
//! `filesDir` (`LexiconCache`), where the engine mmaps it as before.

use std::ffi::c_int;
use std::fs::File;
use std::io::{self, Read, Write};
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::os::unix::fs::FileExt;

/// The build compresses with `zstd -19` and no `--long` (window 8 MiB). Frames
/// that ask for a larger window are rejected so the decoder never allocates
/// more than this inside the keyboard process.
const WINDOW_LOG_MAX: u32 = 23;
const OUTPUT_CHUNK: usize = 256 * 1024;

/// `[offset, offset + length)` of a borrowed fd, read with `pread` so the
/// shared file offset of the caller's descriptor is never moved.
struct FdRange {
    file: ManuallyDrop<File>,
    pos: u64,
    end: u64,
}

impl Read for FdRange {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.end - self.pos).unwrap_or(usize::MAX);
        let want = buf.len().min(left);
        if want == 0 {
            return Ok(0);
        }
        let n = self.file.read_at(&mut buf[..want], self.pos)?;
        if n == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "zstd input ends before its declared length"));
        }
        self.pos += n as u64;
        Ok(n)
    }
}

fn decode(input: FdRange, output: &mut File) -> io::Result<()> {
    let mut decoder = zstd::stream::read::Decoder::new(input)?;
    decoder.window_log_max(WINDOW_LOG_MAX)?;
    let mut chunk = vec![0u8; OUTPUT_CHUNK];
    loop {
        let n = decoder.read(&mut chunk)?;
        if n == 0 {
            return Ok(());
        }
        output.write_all(&chunk[..n])?;
    }
}

/// Decodes the zstd stream at `[offset, offset + length)` of `in_fd` into
/// `out_fd` (written from its current position). Returns 1 on success, 0 on a
/// bad argument, an I/O error, a corrupt frame, a checksum mismatch or a frame
/// whose window exceeds 8 MiB. Neither descriptor is closed or repositioned
/// (`out_fd` advances by the bytes written).
///
/// # Safety
/// `in_fd` and `out_fd` must be open descriptors owned by the caller for the
/// whole call; `in_fd` readable with `pread`, `out_fd` writable.
#[no_mangle]
#[allow(unsafe_code)]
pub unsafe extern "C" fn mp_lexicon_zstd_decode_fd(in_fd: c_int, offset: i64, length: i64, out_fd: c_int) -> c_int {
    if in_fd < 0 || out_fd < 0 || offset < 0 || length <= 0 {
        return 0;
    }
    // SAFETY: the caller keeps in_fd open for the call; ManuallyDrop never closes it.
    let input = ManuallyDrop::new(unsafe { File::from_raw_fd(in_fd) });
    // SAFETY: the caller keeps out_fd open for the call; ManuallyDrop never closes it.
    let mut output = ManuallyDrop::new(unsafe { File::from_raw_fd(out_fd) });
    let range = FdRange { file: input, pos: offset as u64, end: offset as u64 + length as u64 };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| decode(range, &mut output)))
        .map_or(0, |r| c_int::from(r.is_ok()))
}

#[cfg(test)]
#[allow(unsafe_code)]
mod tests {
    use super::*;
    use std::io::{Seek, SeekFrom};
    use std::os::fd::AsRawFd;

    fn sample() -> Vec<u8> {
        (0..3_000_000u32).flat_map(|i| (i.wrapping_mul(2_654_435_761) >> 13).to_le_bytes()).collect()
    }

    /// Writes `prefix` then `frame` to a temp file and decodes the frame range into another one.
    fn decode_after_prefix(frame: &[u8]) -> (c_int, Vec<u8>) {
        let prefix = b"APK bytes before the stored asset";
        let dir = std::env::temp_dir().join(format!("mp-zstd-{}-{}", std::process::id(), frame.len()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut input = File::create(dir.join("in")).unwrap();
        input.write_all(prefix).unwrap();
        input.write_all(frame).unwrap();
        let input = File::open(dir.join("in")).unwrap();
        let mut output = File::options().read(true).write(true).create(true).truncate(true).open(dir.join("out")).unwrap();
        // SAFETY: both descriptors stay open for the whole call.
        let ok = unsafe { mp_lexicon_zstd_decode_fd(input.as_raw_fd(), prefix.len() as i64, frame.len() as i64, output.as_raw_fd()) };
        output.seek(SeekFrom::Start(0)).unwrap();
        let mut decoded = Vec::new();
        output.read_to_end(&mut decoded).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        (ok, decoded)
    }

    #[test]
    fn decodes_a_range_byte_identical() {
        let data = sample();
        let frame = zstd::stream::encode_all(&data[..], 19).unwrap();
        assert_eq!(decode_after_prefix(&frame), (1, data));
    }

    #[test]
    fn rejects_a_window_over_8_mib() {
        let data = sample();
        let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 3).unwrap();
        encoder.set_parameter(zstd::stream::raw::CParameter::WindowLog(27)).unwrap();
        encoder.set_parameter(zstd::stream::raw::CParameter::ContentSizeFlag(false)).unwrap();
        encoder.write_all(&data).unwrap();
        let frame = encoder.finish().unwrap();
        assert_eq!(decode_after_prefix(&frame).0, 0);
    }
}
